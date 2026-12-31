//! A simulated ring: one simulated device per ring position, below the real drivers.
//!
//! A simulated device is written from the device's manual, not from its driver, and refuses
//! what the real device refuses. It has no clock: a period passes for it with every exchange,
//! whether its frame reached the device or not, and a test can let time pass without one.
//!
//! The world sits behind one mutex shared by the cycle thread, the mailbox thread and the test's
//! [`SimHandle`]. That lock exists only in simulation; the real bus shares none with the cycle.

use super::{
    Bus, BusError, BusMailbox, DEFAULT_MAX_DEVICES, ExchangeError, Identity, MailboxError, PDI_LEN,
    expected_working_counter,
};
use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The SDO abort code for an object that doesn't exist (ETG.1000.6).
pub const ABORT_NO_OBJECT: u32 = 0x0602_0000;
/// The SDO abort code for a write to a read-only object.
pub const ABORT_READ_ONLY: u32 = 0x0601_0002;

pub trait SimDevice: Send + Any {
    fn identity(&self) -> Identity;

    /// Process data bytes `(inputs, outputs)`, in the real device's layout, under the mapping
    /// the device holds now.
    fn image_sizes(&self) -> (usize, usize);

    /// The object dictionary. An object the real device lacks is refused with the same abort code.
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32>;

    /// A write the real device refuses is refused with the same abort code.
    fn sdo_write(&mut self, _index: u16, _sub: u8, _data: &[u8]) -> Result<(), u32> {
        Err(ABORT_READ_ONLY)
    }

    /// A write to one of the device's EtherCAT registers.
    fn register_write(&mut self, _address: u16, _data: &[u8]) {}

    /// The ring resets the device, with which every set-up of the ring begins: it lets go of
    /// what it drives. The rest of its state stays. Assumed of every device, not seen on a bench.
    fn enter_pre_op(&mut self) {}

    /// The device loses its supply: what it drives goes off, and it comes back in the state it
    /// has after power-on. What the world around it does to it, such as a level on an input,
    /// stays. Assumed of every device from what its manual says of power-on.
    fn lose_supply(&mut self) {}

    /// The ring asks for SAFE-OP. A real device that refuses names why.
    fn enter_safe_op(&mut self) -> Result<(), String> {
        Ok(())
    }

    /// One period: take the outputs, advance by `period`, produce the inputs.
    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration);

    /// So much time passed in which no frame reached the device. What the real device does by
    /// itself then; a device that does not say does nothing.
    // Provisional name.
    fn without_a_frame(&mut self, _passed: Duration) {}
}

pub struct SimBus {
    world: Arc<Mutex<World>>,
}

/// Controls the world around a [`SimBus`] from a test: field inputs, faults, recordings.
#[derive(Clone)]
pub struct SimHandle {
    world: Arc<Mutex<World>>,
}

#[derive(Clone)]
pub struct SimMailbox {
    world: Arc<Mutex<World>>,
}

/// A step of the ring's set-up, for a test that has it fail there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetUpStep {
    Discovery,
    ProcessData,
    SafeOp,
    Op,
}

/// Whether a device has its supply, and what the ring gave it.
///
/// Seen on a bench, of an EL2008 whose supply was taken away and put back
/// (`polymx-demos/RESULTS.md`, "a terminal that drops off the ring"): frames go on to come back,
/// the terminal takes no part in the exchanges any more, also not with its supply back, and a
/// new set-up of the ring finds it. Assumed: that it is the address that is missing then, so
/// that it is counted on the ring and does not answer by its address, and that a drive does the
/// same.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Supply {
    /// On, with the address and the set-up the ring gave it.
    On,
    /// Off. No frame reaches it.
    Lost,
    /// On again, without its address and its set-up.
    Back,
}

struct World {
    devices: Vec<Box<dyn SimDevice>>,
    /// Per ring position: the device takes part in the start-up and the exchanges. A device
    /// that doesn't stays in PRE-OP.
    declared: Vec<bool>,
    inputs: Vec<Vec<u8>>,
    /// Staged by the cycle for the next exchange.
    outputs: Vec<Vec<u8>>,
    /// What the devices received in the last exchange.
    exchanged: Vec<Vec<u8>>,
    period: Duration,
    pdi_len: usize,
    max_devices: usize,
    exchanges: u64,
    operational: bool,
    failing: bool,
    /// Per ring position: the device takes no part in the exchanges for now, as one that is
    /// off the ring.
    silent: Vec<bool>,
    /// Per ring position: the outputs of the last periods the device has not acted on yet, the
    /// oldest first, and `None` for a period without a frame.
    late: Vec<VecDeque<Option<Vec<u8>>>>,
    /// Per ring position.
    supply: Vec<Supply>,
    /// How often the ring's set-up began.
    set_ups: u64,
    set_ups_fail_at: Option<SetUpStep>,
    set_ups_take: Duration,
    /// The working counter of an exchange every declared device took part in. Known once the
    /// process image is laid out.
    expected_working_counter: u16,
    recording: Option<Vec<Vec<Vec<u8>>>>,
    mailbox_delay: Duration,
    /// Every startup SDO write: position, index, subindex, data, accepted.
    sdo_writes: Vec<(u16, u16, u8, Vec<u8>, bool)>,
    /// Per ring position: the bytes written to the device's registers through the mailbox, by
    /// address. A register nothing was written to reads 0.
    registers: Vec<BTreeMap<u16, u8>>,
}

impl SimBus {
    /// The ring as whoever simulates it builds it.
    pub fn with_ring(devices: Vec<Box<dyn SimDevice>>, period: Duration) -> (SimBus, SimHandle) {
        let inputs = devices.iter().map(|d| vec![0; d.image_sizes().0]).collect();
        let outputs: Vec<Vec<u8>> = devices.iter().map(|d| vec![0; d.image_sizes().1]).collect();
        let world = World {
            declared: vec![true; devices.len()],
            silent: vec![false; devices.len()],
            late: vec![VecDeque::new(); devices.len()],
            supply: vec![Supply::On; devices.len()],
            set_ups: 0,
            set_ups_fail_at: None,
            set_ups_take: Duration::ZERO,
            expected_working_counter: 0,
            registers: vec![BTreeMap::new(); devices.len()],
            devices,
            inputs,
            exchanged: outputs.clone(),
            outputs,
            period,
            pdi_len: PDI_LEN,
            max_devices: DEFAULT_MAX_DEVICES,
            exchanges: 0,
            operational: false,
            failing: false,
            recording: None,
            mailbox_delay: Duration::ZERO,
            sdo_writes: Vec::new(),
        };
        let world = Arc::new(Mutex::new(world));
        (SimBus { world: world.clone() }, SimHandle { world })
    }
}

impl World {
    /// A period passes in which no frame reaches any device.
    fn without_a_frame(&mut self) {
        for position in 0..self.devices.len() {
            if self.declared[position] {
                self.pass_a_period(position, false);
            }
        }
    }

    /// A period of the device at a position, in which a frame reaches it or none does.
    fn pass_a_period(&mut self, position: usize, reached: bool) {
        let sent = reached.then_some(&self.outputs[position][..]);
        let late = &mut self.late[position];
        let before;
        let acts_on = if late.is_empty() {
            sent
        } else {
            late.push_back(sent.map(<[u8]>::to_vec));
            before = late.pop_front().flatten();
            before.as_deref()
        };
        let device = &mut self.devices[position];
        match acts_on {
            Some(outputs) => device.exchange(outputs, &mut self.inputs[position], self.period),
            None => device.without_a_frame(self.period),
        }
    }

    /// The device at a ring position as it is reached by its address.
    fn device(&mut self, position: u16) -> Result<&mut Box<dyn SimDevice>, MailboxError> {
        let position = usize::from(position);
        // A position that is empty, or whose device stays in PRE-OP.
        if !self.declared.get(position).copied().unwrap_or(false) {
            return Err(MailboxError::NoSuchDevice);
        }
        if self.failing || !self.is_on_the_ring(position) || self.supply[position] == Supply::Back {
            return Err(MailboxError::Bus(format!("position {position} does not answer")));
        }
        Ok(&mut self.devices[position])
    }

    /// Whether frames reach the device at a position.
    fn is_on_the_ring(&self, position: usize) -> bool {
        !self.silent[position] && self.supply[position] != Supply::Lost
    }

    /// An error where a test has the ring's set-up fail at this step.
    fn reach(&self, step: SetUpStep) -> Result<(), BusError> {
        match self.failing || self.set_ups_fail_at == Some(step) {
            true => Err(BusError(format!("the simulated ring fails at {step:?}"))),
            false => Ok(()),
        }
    }
}

fn lock(world: &Mutex<World>) -> MutexGuard<'_, World> {
    world.lock().expect("a thread panicked while holding the simulated world")
}

impl Bus for SimBus {
    type Mailbox = SimMailbox;

    fn simulated(&self) -> bool {
        true
    }

    fn discover(&mut self, declared: &[u16]) -> Result<Vec<Identity>, BusError> {
        // The time passes without holding the world the cycle needs.
        let takes = lock(&self.world).set_ups_take;
        std::thread::sleep(takes);
        let world = &mut *lock(&self.world);
        world.set_ups += 1;
        world.operational = false;
        world.reach(SetUpStep::Discovery)?;
        for (position, takes_part) in (0..).zip(&mut world.declared) {
            *takes_part = declared.contains(&position);
        }
        let mut found = Vec::new();
        for position in 0..world.devices.len() {
            if !world.is_on_the_ring(position) {
                continue;
            }
            world.supply[position] = Supply::On;
            world.devices[position].enter_pre_op();
            found.push(world.devices[position].identity());
        }
        Ok(found)
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        lock(&self.world).device(position)?.sdo_read(index, sub).map_err(MailboxError::Abort)
    }

    fn sdo_write(&mut self, position: u16, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        let world = &mut *lock(&self.world);
        let device = world.device(position)?;
        let result = device.sdo_write(index, sub, data).map_err(MailboxError::Abort);
        world.sdo_writes.push((position, index, sub, data.to_vec(), result.is_ok()));
        result
    }

    fn register_write(&mut self, position: u16, address: u16, data: &[u8]) -> Result<(), BusError> {
        lock(&self.world)
            .device(position)
            .map_err(|error| BusError(format!("position {position}: {error}")))?
            .register_write(address, data);
        Ok(())
    }

    fn map_process_data(&mut self) -> Result<(), BusError> {
        let world = &mut *lock(&self.world);
        world.reach(SetUpStep::ProcessData)?;
        for (position, device) in world.devices.iter().enumerate() {
            let (inputs, outputs) = device.image_sizes();
            world.inputs[position] = vec![0; inputs];
            world.outputs[position] = vec![0; outputs];
            world.exchanged[position] = vec![0; outputs];
        }
        let declared = world.devices.iter().zip(&world.declared);
        let image_sizes = declared.filter(|(_, declared)| **declared).map(|(d, _)| d.image_sizes());
        world.expected_working_counter = expected_working_counter(image_sizes);
        Ok(())
    }

    fn go_safe_op(&mut self) -> Result<(), BusError> {
        let world = &mut *lock(&self.world);
        world.reach(SetUpStep::SafeOp)?;
        for (position, device) in world.devices.iter_mut().enumerate() {
            if !world.declared[position] {
                continue;
            }
            device.enter_safe_op().map_err(|why| {
                BusError(format!("position {position} ({}) refused SAFE-OP: {why}", device.identity().name))
            })?;
        }
        Ok(())
    }

    fn go_op(&mut self) -> Result<(), BusError> {
        let world = &mut *lock(&self.world);
        world.reach(SetUpStep::Op)?;
        world.operational = true;
        Ok(())
    }

    fn image_sizes(&self, position: u16) -> (usize, usize) {
        let world = lock(&self.world);
        let position = usize::from(position);
        (world.inputs[position].len(), world.outputs[position].len())
    }

    fn pdi_len(&self) -> usize {
        lock(&self.world).pdi_len
    }

    fn max_devices(&self) -> usize {
        lock(&self.world).max_devices
    }

    fn exchange(&mut self) -> Result<(), ExchangeError> {
        let world = &mut *lock(&self.world);
        assert!(world.operational, "exchange before the ring is operational");
        if world.failing {
            world.without_a_frame();
            return Err(ExchangeError::NoResponse);
        }
        // The frame passes every device that is on the ring, also when another is not: those
        // take their outputs and give their inputs, and the counter tells that one did not.
        let mut working_counter = 0;
        for position in 0..world.devices.len() {
            if !world.declared[position] {
                continue;
            }
            if world.silent[position] || world.supply[position] != Supply::On {
                world.pass_a_period(position, false);
                continue;
            }
            world.pass_a_period(position, true);
            world.exchanged[position].copy_from_slice(&world.outputs[position]);
            let image_sizes = (world.inputs[position].len(), world.outputs[position].len());
            working_counter += expected_working_counter([image_sizes]);
        }
        world.exchanges += 1;
        if let Some(recording) = &mut world.recording {
            recording.push(world.exchanged.clone());
        }
        match working_counter == world.expected_working_counter {
            true => Ok(()),
            false => Err(ExchangeError::Incomplete),
        }
    }

    fn read_inputs(&mut self, position: u16, into: &mut [u8]) {
        into.copy_from_slice(&lock(&self.world).inputs[usize::from(position)]);
    }

    fn write_outputs(&mut self, position: u16, from: &[u8]) {
        lock(&self.world).outputs[usize::from(position)].copy_from_slice(from);
    }

    fn mailbox(&self) -> SimMailbox {
        SimMailbox { world: self.world.clone() }
    }
}

impl BusMailbox for SimMailbox {
    fn count_devices(&mut self) -> Result<usize, MailboxError> {
        let world = lock(&self.world);
        if world.failing {
            return Err(MailboxError::Bus("no frame came back".into()));
        }
        Ok((0..world.devices.len()).filter(|position| world.is_on_the_ring(*position)).count())
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let (reply, delay) = {
            let world = &mut *lock(&self.world);
            let device = world.device(position)?;
            (device.sdo_read(index, sub).map_err(MailboxError::Abort), world.mailbox_delay)
        };
        // A slow device answers late, without holding the world the cycle needs.
        std::thread::sleep(delay);
        reply
    }

    fn sdo_write(&mut self, position: u16, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        let (reply, delay) = {
            let world = &mut *lock(&self.world);
            let device = world.device(position)?;
            let reply = device.sdo_write(index, sub, data).map_err(MailboxError::Abort);
            world.sdo_writes.push((position, index, sub, data.to_vec(), reply.is_ok()));
            (reply, world.mailbox_delay)
        };
        std::thread::sleep(delay);
        reply
    }

    fn register_read(&mut self, position: u16, address: u16, bytes: usize) -> Result<Vec<u8>, MailboxError> {
        let world = &mut *lock(&self.world);
        world.device(position)?;
        let written = &world.registers[usize::from(position)];
        let at = |offset: usize| u16::try_from(usize::from(address) + offset).ok();
        let byte = |offset| at(offset).and_then(|address| written.get(&address)).copied().unwrap_or(0);
        Ok((0..bytes).map(byte).collect())
    }

    fn register_write(&mut self, position: u16, address: u16, data: &[u8]) -> Result<(), MailboxError> {
        let world = &mut *lock(&self.world);
        world.device(position)?.register_write(address, data);
        let written = &mut world.registers[usize::from(position)];
        for (offset, byte) in data.iter().enumerate() {
            if let Ok(address) = u16::try_from(usize::from(address) + offset) {
                written.insert(address, *byte);
            }
        }
        Ok(())
    }
}

impl SimHandle {
    /// Gives a test access to one simulated device by its concrete type.
    pub fn with_device<D: SimDevice, R>(&self, position: u16, f: impl FnOnce(&mut D) -> R) -> R {
        let world = &mut *lock(&self.world);
        let device: &mut dyn Any = world.devices[usize::from(position)].as_mut();
        f(device.downcast_mut::<D>().expect("the simulated device at this position is another type"))
    }

    /// The outputs the device at `position` received in the last exchange.
    pub fn outputs(&self, position: u16) -> Vec<u8> {
        lock(&self.world).exchanged[usize::from(position)].clone()
    }

    /// How much process data the ring carries, where a test wants another length than the real
    /// ring's.
    pub fn set_pdi_len(&self, bytes: usize) {
        lock(&self.world).pdi_len = bytes;
    }

    /// How many devices the ring carries, likewise.
    pub fn set_max_devices(&self, devices: usize) {
        lock(&self.world).max_devices = devices;
    }

    /// Makes every exchange and everything else that needs a frame fail, as a pulled cable
    /// would, until set back.
    pub fn set_failing(&self, failing: bool) {
        lock(&self.world).failing = failing;
    }

    /// Lets time pass for every device without the cycle running, as when the server is late:
    /// no frame reaches any of them. It passes in whole periods.
    pub fn pass_without_a_frame(&self, time: Duration) {
        let world = &mut *lock(&self.world);
        for _ in 0..time.as_nanos().div_ceil(world.period.as_nanos().max(1)) {
            world.without_a_frame();
        }
    }

    /// The device at a position acts on what it is sent so many periods later from now on.
    pub fn set_late(&self, position: u16, periods: usize) {
        let world = &mut *lock(&self.world);
        let position = usize::from(position);
        world.late[position] = vec![None; periods].into();
    }

    /// Takes the device at `position` off the ring until set back: the frame still comes back,
    /// without that device having taken part. The device does what it does without a frame and
    /// answers as before once it is back, as one behind a cable that was pulled. One that loses
    /// its supply needs [`lose_supply`](Self::lose_supply).
    pub fn set_silent(&self, position: u16, silent: bool) {
        lock(&self.world).silent[usize::from(position)] = silent;
    }

    /// Takes every device behind `position` off the ring until set back, as those behind a
    /// device that lost its supply are: the device before it returns the frame. They keep their
    /// state. Assumed, not seen on a bench.
    pub fn cut_off_behind(&self, position: u16, cut_off: bool) {
        lock(&self.world).silent[usize::from(position) + 1..].fill(cut_off);
    }

    /// Takes the supply of the device at `position` away. It is off the ring, and comes back
    /// with [`return_supply`](Self::return_supply) as it is after power-on.
    pub fn lose_supply(&self, position: u16) {
        let world = &mut *lock(&self.world);
        world.supply[usize::from(position)] = Supply::Lost;
        world.devices[usize::from(position)].lose_supply();
    }

    /// Gives the device at `position` its supply back. It is on the ring again without its
    /// address and its set-up: it takes no part in the exchanges and does not answer by its
    /// address until the ring is set up again.
    pub fn return_supply(&self, position: u16) {
        lock(&self.world).supply[usize::from(position)] = Supply::Back;
    }

    /// Puts another device in the place of the one at `position`, which nothing set up yet.
    pub fn replace_device(&self, position: u16, device: Box<dyn SimDevice>) {
        let world = &mut *lock(&self.world);
        world.devices[usize::from(position)] = device;
        world.supply[usize::from(position)] = Supply::Back;
    }

    /// Makes every set-up of the ring fail at a step until set back, as a device that is not
    /// ready for it does.
    pub fn fail_set_ups_at(&self, step: Option<SetUpStep>) {
        lock(&self.world).set_ups_fail_at = step;
    }

    /// How long the discovery of the ring takes from now on.
    pub fn set_ups_take(&self, time: Duration) {
        lock(&self.world).set_ups_take = time;
    }

    /// How often a set-up of the ring began, the start's counted.
    pub fn set_ups(&self) -> u64 {
        lock(&self.world).set_ups
    }

    /// The working counter of an exchange every declared device takes part in, once the ring
    /// is started.
    pub fn expected_working_counter(&self) -> u16 {
        lock(&self.world).expected_working_counter
    }

    pub fn exchanges(&self) -> u64 {
        lock(&self.world).exchanges
    }

    /// Starts keeping every output image the devices receive.
    pub fn record(&self) {
        lock(&self.world).recording = Some(Vec::new());
    }

    /// Every output image since [`record`](Self::record), per exchange, per ring position.
    pub fn recorded(&self) -> Vec<Vec<Vec<u8>>> {
        lock(&self.world).recording.clone().unwrap_or_default()
    }

    /// Every startup SDO write so far: position, index, subindex, data, accepted.
    pub fn sdo_writes(&self) -> Vec<(u16, u16, u8, Vec<u8>, bool)> {
        lock(&self.world).sdo_writes.clone()
    }

    pub fn set_mailbox_delay(&self, delay: Duration) {
        lock(&self.world).mailbox_delay = delay;
    }
}
