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
use std::collections::BTreeMap;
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
        (
            SimBus {
                world: world.clone(),
            },
            SimHandle { world },
        )
    }
}

impl World {
    /// A period passes in which no frame reaches any device.
    fn without_a_frame(&mut self) {
        for (device, _) in self.devices.iter_mut().zip(&self.declared).filter(|(_, declared)| **declared) {
            device.without_a_frame(self.period);
        }
    }

    /// The device at a ring position, unless the position is empty or its device stays in PRE-OP.
    fn device(&mut self, position: u16) -> Option<&mut Box<dyn SimDevice>> {
        let position = usize::from(position);
        let declared = self.declared.get(position).copied().unwrap_or(false);
        self.devices.get_mut(position).filter(|_| declared)
    }
}

fn lock(world: &Mutex<World>) -> MutexGuard<'_, World> {
    world
        .lock()
        .expect("a thread panicked while holding the simulated world")
}

impl Bus for SimBus {
    type Mailbox = SimMailbox;

    fn discover(&mut self, declared: &[u16]) -> Result<Vec<Identity>, BusError> {
        let world = &mut *lock(&self.world);
        for (position, takes_part) in (0..).zip(&mut world.declared) {
            *takes_part = declared.contains(&position);
        }
        Ok(world.devices.iter().map(|d| d.identity()).collect())
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        lock(&self.world)
            .device(position)
            .ok_or(MailboxError::NoSuchDevice)?
            .sdo_read(index, sub)
            .map_err(MailboxError::Abort)
    }

    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError> {
        let world = &mut *lock(&self.world);
        let device = world.device(position).ok_or(MailboxError::NoSuchDevice)?;
        let result = device.sdo_write(index, sub, data).map_err(MailboxError::Abort);
        world.sdo_writes.push((position, index, sub, data.to_vec(), result.is_ok()));
        result
    }

    fn register_write(
        &mut self,
        position: u16,
        address: u16,
        data: &[u8],
    ) -> Result<(), BusError> {
        lock(&self.world)
            .device(position)
            .ok_or_else(|| BusError(format!("no device at position {position}")))?
            .register_write(address, data);
        Ok(())
    }

    fn map_process_data(&mut self) -> Result<(), BusError> {
        let world = &mut *lock(&self.world);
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
        for (position, device) in world.devices.iter_mut().enumerate() {
            if !world.declared[position] {
                continue;
            }
            device.enter_safe_op().map_err(|why| {
                BusError(format!(
                    "position {position} ({}) refused SAFE-OP: {why}",
                    device.identity().name
                ))
            })?;
        }
        Ok(())
    }

    fn go_op(&mut self) -> Result<(), BusError> {
        lock(&self.world).operational = true;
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
        for (position, device) in world.devices.iter_mut().enumerate() {
            if !world.declared[position] {
                continue;
            }
            if world.silent[position] {
                device.without_a_frame(world.period);
                continue;
            }
            device.exchange(
                &world.outputs[position],
                &mut world.inputs[position],
                world.period,
            );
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
        SimMailbox {
            world: self.world.clone(),
        }
    }
}

impl BusMailbox for SimMailbox {
    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let (reply, delay) = {
            let world = &mut *lock(&self.world);
            let device = world.device(position).ok_or(MailboxError::NoSuchDevice)?;
            (
                device.sdo_read(index, sub).map_err(MailboxError::Abort),
                world.mailbox_delay,
            )
        };
        // A slow device answers late, without holding the world the cycle needs.
        std::thread::sleep(delay);
        reply
    }

    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError> {
        let (reply, delay) = {
            let world = &mut *lock(&self.world);
            let device = world.device(position).ok_or(MailboxError::NoSuchDevice)?;
            let reply = device.sdo_write(index, sub, data).map_err(MailboxError::Abort);
            world.sdo_writes.push((position, index, sub, data.to_vec(), reply.is_ok()));
            (reply, world.mailbox_delay)
        };
        std::thread::sleep(delay);
        reply
    }

    fn register_read(&mut self, position: u16, address: u16, bytes: usize) -> Result<Vec<u8>, MailboxError> {
        let world = &mut *lock(&self.world);
        world.device(position).ok_or(MailboxError::NoSuchDevice)?;
        let written = &world.registers[usize::from(position)];
        let at = |offset: usize| u16::try_from(usize::from(address) + offset).ok();
        let byte = |offset| at(offset).and_then(|address| written.get(&address)).copied().unwrap_or(0);
        Ok((0..bytes).map(byte).collect())
    }

    fn register_write(&mut self, position: u16, address: u16, data: &[u8]) -> Result<(), MailboxError> {
        let world = &mut *lock(&self.world);
        world.device(position).ok_or(MailboxError::NoSuchDevice)?.register_write(address, data);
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
        f(device
            .downcast_mut::<D>()
            .expect("the simulated device at this position is another type"))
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

    /// Makes every exchange fail, as a pulled cable would, until set back.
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

    /// Takes the device at `position` off the ring until set back: the frame still comes back,
    /// without that device having taken part. The device does what it does without a frame and
    /// answers as before once it is back; what a real device needs after it lost its supply is
    /// not simulated.
    pub fn set_silent(&self, position: u16, silent: bool) {
        lock(&self.world).silent[usize::from(position)] = silent;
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
