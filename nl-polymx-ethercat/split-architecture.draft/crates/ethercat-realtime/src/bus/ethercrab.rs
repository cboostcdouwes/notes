//! The real ring, through EtherCrab. Nothing outside this file names an EtherCrab type.
//!
//! EtherCrab is async. Its futures run on the calling thread with `async_io::block_on`, which
//! also drives the timers EtherCrab uses for its timeouts; frames go through a TX/RX thread of
//! their own, which runs EtherCrab's loop on a raw socket the same way. The declared devices and
//! their process image live in one group. Every other device is put in a second group that is
//! never taken out of PRE-OP. Both groups hold as many devices as the bus's type says.
//!
//! async-io has a thread of its own beside the threads that block on it, and whichever of them
//! holds its reactor is the one that sees a frame arrive and wakes the TX/RX thread. async-io's
//! thread therefore needs the cycle's priority: see [`async_io_thread_at`].

use super::{
    Bus, BusError, BusMailbox, DEFAULT_MAX_DEVICES, ExchangeError, FRAME_WAITED_FOR, Identity,
    MailboxError, PDI_LEN, expected_working_counter,
};
#[cfg(target_os = "linux")]
use crate::runtime::priority::runs_realtime;
use crate::runtime::or_end_the_process;
use crate::runtime::priority::spawn_realtime;
use async_io::block_on;
use ethercrab::subdevice_group::{Op, PreOp, PreOpPdi, SafeOp};
use ethercrab::{
    Command, DefaultLock, MainDevice, MainDeviceConfig, PduStorage, RegisterAddress,
    SubDeviceGroup, Timeouts, std::ethercat_now,
};
use std::sync::Arc;
use std::time::Duration;

const MAX_FRAMES: usize = 16;
/// Bytes of data one datagram carries at most.
const DATAGRAM_DATA: usize = 1100;
const MAX_PDU_DATA: usize = PduStorage::element_size(DATAGRAM_DATA);
// The whole process image goes round in one datagram. EtherCrab splits a longer image over
// several and adds their working counters up, and a device whose bytes lie in two of them
// counts in both, so [`expected_working_counter`] holds for one datagram only.
const _: () = assert!(PDI_LEN <= DATAGRAM_DATA);
/// Bytes one mailbox read returns at most.
const MAX_SDO_LEN: usize = 64;
/// How long the ring's set-up waits for a device's EEPROM to finish one operation. EtherCrab's
/// own limit (`Timeouts::default`) is far shorter and fails a start on a busy computer: of 189
/// starts under load 10 failed on it, and of 181 with this limit none (measured in a review of
/// this crate on 2026-12-29).
const EEPROM_TIME_LIMIT: Duration = Duration::from_millis(200);

static PDU_STORAGE: PduStorage<MAX_FRAMES, MAX_PDU_DATA> = PduStorage::new();

type GroupIn<const MAX_DEVICES: usize, State> =
    SubDeviceGroup<MAX_DEVICES, PDI_LEN, DefaultLock, State>;
type OpGroup<const MAX_DEVICES: usize> = GroupIn<MAX_DEVICES, Op>;

/// Where the discovery puts each device.
#[derive(Default)]
struct Groups<const MAX_DEVICES: usize> {
    declared: GroupIn<MAX_DEVICES, PreOp>,
    /// Stays in PRE-OP: no process data, no output driven.
    undeclared: SubDeviceGroup<MAX_DEVICES, 1>,
}

/// Per ring position, the device's index in the declared group. `None`: not declared.
type Indexes = Vec<Option<usize>>;

/// A declared device's index in its group, which keeps ring order.
fn group_index(declared: &[u16], position: u16) -> Option<usize> {
    let before = declared.iter().filter(|other| **other < position).count();
    declared.contains(&position).then_some(before)
}

/// The declared devices' group in the state the start-up has reached.
#[derive(Clone)]
enum Group<const MAX_DEVICES: usize> {
    Undiscovered,
    PreOp(Arc<GroupIn<MAX_DEVICES, PreOp>>),
    /// PRE-OP with the process image laid out.
    Mapped(Arc<GroupIn<MAX_DEVICES, PreOpPdi>>),
    SafeOp(Arc<GroupIn<MAX_DEVICES, SafeOp>>),
    Op(Arc<OpGroup<MAX_DEVICES>>),
}

/// Runs `$body` on the declared device at `$position`, whatever state the group is in.
macro_rules! with_device {
    ($bus:expr, $position:expr, |$device:ident| $body:expr) => {{
        let index = $bus.indexes.get(usize::from($position)).copied().flatten();
        match (index, &$bus.group) {
            (None, _) | (_, Group::Undiscovered) => Err(MailboxError::NoSuchDevice),
            (Some(index), Group::PreOp(group)) => group
                .subdevice($bus.main, index)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
            (Some(index), Group::Mapped(group)) => group
                .subdevice($bus.main, index)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
            (Some(index), Group::SafeOp(group)) => group
                .subdevice($bus.main, index)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
            (Some(index), Group::Op(group)) => group
                .subdevice($bus.main, index)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
        }
    }};
}

/// The name async-io gives its own thread (`unparker` in its `driver.rs`).
#[cfg(target_os = "linux")]
const ASYNC_IO_THREAD: &str = "async-io";

/// Starts async-io's own thread under `SCHED_FIFO` at `priority`, the cycle's, and checks that
/// it runs there.
///
/// async-io spawns that thread at its first use in a process, and a thread starts with the
/// scheduling of the thread that spawns it. So a thread at the priority uses async-io once,
/// before anything else here does. Without it that thread runs under the default scheduler,
/// and whenever it is the one that sees a frame arrive, the TX/RX thread waits until the rest
/// of the computer lets it run.
///
/// The check is what catches a process that used async-io before the ring was opened: its
/// thread then exists already, at whatever scheduling it was started with.
#[cfg(target_os = "linux")]
fn async_io_thread_at(priority: i32) -> Result<(), String> {
    let first_use = spawn_realtime("async-io-start", Some(priority), || {
        block_on(async_io::Timer::after(Duration::from_millis(1)));
    })?;
    first_use
        .join()
        .map_err(|_| "the first use of async-io panicked".to_owned())?;
    runs_realtime(ASYNC_IO_THREAD, priority).map_err(|error| {
        format!(
            "{error}: async-io's thread has to be started at the cycle's priority, which only \
             works when nothing in the process used async-io before the ring was opened"
        )
    })
}

/// Takes the group out of its `Arc` for a state change. The mailbox is handed out only in OP.
fn sole<T>(group: Arc<T>) -> T {
    Arc::into_inner(group).unwrap_or_else(|| panic!("the group is shared before the ring is in OP"))
}

/// The real ring, for up to `MAX_DEVICES` devices on it, declared or not. A power of two.
pub struct EthercrabBus<const MAX_DEVICES: usize = DEFAULT_MAX_DEVICES> {
    main: &'static MainDevice<'static>,
    group: Group<MAX_DEVICES>,
    indexes: Indexes,
    /// The working counter of an exchange every declared device took part in. Known once the
    /// process image is laid out.
    expected_working_counter: u16,
    /// The expected working counter and that of the first exchange in OP, as they were logged
    /// last.
    logged_counters: Option<(u16, Option<u16>)>,
}

pub struct EthercrabMailbox<const MAX_DEVICES: usize> {
    main: &'static MainDevice<'static>,
    group: Group<MAX_DEVICES>,
    indexes: Indexes,
}

impl EthercrabBus {
    /// [`with_max_devices`](Self::with_max_devices) for a ring of the default length.
    pub fn open(interface: &str, priority: Option<i32>) -> Result<EthercrabBus, BusError> {
        EthercrabBus::with_max_devices(interface, priority)
    }
}

impl<const MAX_DEVICES: usize> EthercrabBus<MAX_DEVICES> {
    /// Opens the network interface and starts the TX/RX thread. Once per process: the PDU
    /// storage is static. `priority` is the cycle thread's `SCHED_FIFO` priority; the TX/RX
    /// thread and async-io's own thread run at it too, since every exchange waits for them.
    /// With a priority, a process that used async-io before this call is refused.
    pub fn with_max_devices(
        interface: &str,
        priority: Option<i32>,
    ) -> Result<EthercrabBus<MAX_DEVICES>, BusError> {
        let (tx, rx, pdu_loop) = PDU_STORAGE
            .try_split()
            .map_err(|_| BusError("the EtherCrab bus can be opened once per process".into()))?;
        let timeouts = Timeouts {
            pdu: FRAME_WAITED_FOR,
            wait_loop_delay: Duration::from_millis(2),
            mailbox_response: Duration::from_millis(1000),
            eeprom: EEPROM_TIME_LIMIT,
            ..Default::default()
        };
        let main: &'static MainDevice<'static> = Box::leak(Box::new(MainDevice::new(
            pdu_loop,
            timeouts,
            MainDeviceConfig::default(),
        )));

        let interface = interface.to_owned();
        #[cfg(target_os = "linux")]
        if let Some(priority) = priority {
            async_io_thread_at(priority).map_err(BusError)?;
        }
        #[cfg(unix)]
        let frames = ethercrab::std::tx_rx_task(&interface, tx, rx)
            .map_err(|error| BusError(format!("opening the interface {interface}: {error}")))?;
        // EtherCrab's loop for a raw socket: it sends what is queued and takes what comes back,
        // and a frame that never comes back leaves it waiting for the next one, so the ring
        // exchanges again once frames return.
        //
        // It ends for good on a frame that comes back after `FRAME_WAITED_FOR`, whose place is
        // free by then (EtherCrab's issue 403), and on one that cannot be sent. The storage is
        // used up with it, so this process cannot reach the ring any more.
        spawn_realtime("ethercat-txrx", priority, move || {
            or_end_the_process(|| {
                #[cfg(unix)]
                let ended = block_on(frames).map(drop).map_err(|error| error.to_string());
                #[cfg(target_os = "windows")]
                let ended = ethercrab::std::tx_rx_task_blocking(
                    &interface,
                    tx,
                    rx,
                    ethercrab::std::TxRxTaskConfig { spinloop: false },
                )
                .map(drop)
                .map_err(|error| error.to_string());
                panic!("no frame is sent on {interface} any more: {ended:?}");
            });
        })
        .map_err(BusError)?;
        Ok(EthercrabBus {
            main,
            group: Group::Undiscovered,
            indexes: Vec::new(),
            expected_working_counter: 0,
            logged_counters: None,
        })
    }

    /// The index in the group of a device the cycle exchanges with.
    fn index(&self, position: u16) -> usize {
        self.indexes[usize::from(position)].expect("the cycle reaches only declared devices")
    }

    fn op(&self) -> &OpGroup<MAX_DEVICES> {
        match &self.group {
            Group::Op(group) => group,
            _ => panic!("process data access before the ring is operational"),
        }
    }
}

impl<const MAX_DEVICES: usize> Bus for EthercrabBus<MAX_DEVICES> {
    type Mailbox = EthercrabMailbox<MAX_DEVICES>;

    fn simulated(&self) -> bool {
        false
    }

    fn discover(&mut self, declared: &[u16]) -> Result<Vec<Identity>, BusError> {
        let mut identities = Vec::new();
        let mut indexes = Indexes::new();
        // EtherCrab asks for each device's group in ring order.
        let groups = block_on(self.main.init::<MAX_DEVICES, _>(
            ethercat_now,
            Groups::<MAX_DEVICES>::default(),
            |groups: &Groups<MAX_DEVICES>, device| {
                let position = identities.len() as u16;
                let identity = device.identity();
                identities.push(Identity {
                    name: device.name().to_owned(),
                    vendor: identity.vendor_id,
                    product: identity.product_id,
                    revision: identity.revision,
                });
                let index = group_index(declared, position);
                indexes.push(index);
                match index {
                    Some(_) => Ok(&groups.declared),
                    None => Ok(&groups.undeclared),
                }
            },
        ))
        .map_err(error)?;
        self.group = Group::PreOp(Arc::new(groups.declared));
        self.indexes = indexes;
        Ok(identities)
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        with_device!(self, position, |device| block_on(
            device.sdo_read::<heapless::Vec<u8, MAX_SDO_LEN>>(index, sub)
        ))?
        .map(|bytes| bytes.to_vec())
        .map_err(mailbox_error)
    }

    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError> {
        with_device!(self, position, |device| block_on(
            device.sdo_write(index, sub, data)
        ))?
        .map_err(mailbox_error)
    }

    fn register_write(
        &mut self,
        position: u16,
        address: u16,
        data: &[u8],
    ) -> Result<(), BusError> {
        // EtherCrab's register write takes a sized value; registers are 1, 2 or 4 bytes.
        macro_rules! write {
            ($len:literal) => {{
                let value: [u8; $len] = data.try_into().expect("matched on the length");
                with_device!(self, position, |device| block_on(
                    device.register_write(address, value)
                ))
                .map(|result| result.map(drop))
            }};
        }
        let written = match data.len() {
            1 => write!(1),
            2 => write!(2),
            4 => write!(4),
            other => return Err(BusError(format!("a register write of {other} bytes"))),
        };
        written
            .map_err(|_| BusError(format!("no device at position {position}")))?
            .map_err(error)
    }

    fn map_process_data(&mut self) -> Result<(), BusError> {
        let Group::PreOp(group) = std::mem::replace(&mut self.group, Group::Undiscovered) else {
            return Err(BusError("laying out the process image before discovery".into()));
        };
        let group = block_on(sole(group).into_pre_op_pdi(self.main)).map_err(error)?;
        let image_sizes = group
            .iter(self.main)
            .map(|device| (device.inputs_raw().len(), device.outputs_raw().len()));
        self.expected_working_counter = expected_working_counter(image_sizes);
        self.group = Group::Mapped(Arc::new(group));
        Ok(())
    }

    fn go_safe_op(&mut self) -> Result<(), BusError> {
        let Group::Mapped(group) = std::mem::replace(&mut self.group, Group::Undiscovered) else {
            return Err(BusError("going to SAFE-OP before the process image is laid out".into()));
        };
        let group = block_on(sole(group).into_safe_op(self.main)).map_err(error)?;
        self.group = Group::SafeOp(Arc::new(group));
        Ok(())
    }

    fn go_op(&mut self) -> Result<(), BusError> {
        let Group::SafeOp(group) = std::mem::replace(&mut self.group, Group::Undiscovered) else {
            return Err(BusError("going to OP before SAFE-OP".into()));
        };
        let group = sole(group);
        let (group, first) = block_on(async {
            // Feeds the SyncManager watchdogs before the switch to OP.
            group.tx_rx(self.main).await?;
            let group = group.into_op(self.main).await?;
            let first = group.tx_rx(self.main).await.ok();
            Ok((group, first.map(|response| response.working_counter)))
        })
        .map_err(error)?;
        // Said here, where logging is allowed: the cycle counts an exchange with another working
        // counter as failed and cannot say what it got. Not said again where a further set-up
        // of the ring finds the same.
        let whole = self.expected_working_counter;
        if self.logged_counters.replace((whole, first)) != Some((whole, first)) {
            match first {
                Some(counter) if counter == whole => {
                    tracing::info!("an exchange every device takes part in has working counter {whole}");
                }
                got => tracing::warn!(
                    "the first exchange in OP came back with working counter {got:?}, where one \
                     every device takes part in has {whole}"
                ),
            }
        }
        self.group = Group::Op(Arc::new(group));
        Ok(())
    }

    fn pdi_len(&self) -> usize {
        PDI_LEN
    }

    fn max_devices(&self) -> usize {
        MAX_DEVICES
    }

    fn image_sizes(&self, position: u16) -> (usize, usize) {
        let index = self.index(position);
        macro_rules! sizes {
            ($group:expr) => {{
                let device = $group
                    .subdevice(self.main, index)
                    .expect("the index is the discovery's");
                (device.inputs_raw().len(), device.outputs_raw().len())
            }};
        }
        match &self.group {
            Group::Mapped(group) => sizes!(group),
            Group::SafeOp(group) => sizes!(group),
            Group::Op(group) => sizes!(group),
            _ => panic!("image sizes before the process image is laid out"),
        }
    }

    fn exchange(&mut self) -> Result<(), ExchangeError> {
        let response = block_on(self.op().tx_rx(self.main)).map_err(|error| match error {
            ethercrab::error::Error::Timeout(_) => ExchangeError::NoResponse,
            _ => ExchangeError::Bus,
        })?;
        // The working counter is what tells that every device took part: one that is off the
        // ring, or that did not process the datagram, leaves it short. The states EtherCrab
        // reads along cannot tell that. It takes each device's state from the datagram that
        // asked for it without looking at that datagram's own counter, so a device that did not
        // answer reads as no state at all, and `all_op` puts the states together in a way in
        // which no state adds nothing. What `all_op` does tell is a device that answers from
        // another state than OP.
        let whole = response.working_counter == self.expected_working_counter;
        if !whole || !response.all_op() {
            return Err(ExchangeError::Incomplete);
        }
        Ok(())
    }

    fn read_inputs(&mut self, position: u16, into: &mut [u8]) {
        let device = self
            .op()
            .subdevice(self.main, self.index(position))
            .expect("the index is the discovery's");
        into.copy_from_slice(&device.inputs_raw());
    }

    fn write_outputs(&mut self, position: u16, from: &[u8]) {
        let device = self
            .op()
            .subdevice(self.main, self.index(position))
            .expect("the index is the discovery's");
        device.outputs_raw_mut().copy_from_slice(from);
    }

    fn mailbox(&self) -> EthercrabMailbox<MAX_DEVICES> {
        EthercrabMailbox {
            main: self.main,
            group: self.group.clone(),
            indexes: self.indexes.clone(),
        }
    }
}

impl<const MAX_DEVICES: usize> BusMailbox for EthercrabMailbox<MAX_DEVICES> {
    /// Every device a broadcast read passes adds 1 to its working counter. EtherCrab gives that
    /// counter out only where it is not the one asked for, so none is asked for.
    fn count_devices(&mut self) -> Result<usize, MailboxError> {
        let read = Command::brd(RegisterAddress::Type.into()).with_wkc(0);
        match block_on(read.receive::<u8>(self.main)) {
            Ok(_) => Ok(0),
            Err(ethercrab::error::Error::WorkingCounter { received, .. }) => Ok(received.into()),
            Err(error) => Err(mailbox_error(error)),
        }
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        with_device!(self, position, |device| block_on(
            device.sdo_read::<heapless::Vec<u8, MAX_SDO_LEN>>(index, sub)
        ))?
        .map(|bytes| bytes.to_vec())
        .map_err(mailbox_error)
    }

    /// EtherCrab reads and writes a register as a value of a fixed size: 1, 2, 4 or 8 bytes
    /// are taken here, which covers every register of the controller's description.
    fn register_read(&mut self, position: u16, address: u16, bytes: usize) -> Result<Vec<u8>, MailboxError> {
        macro_rules! read {
            ($len:literal) => {
                with_device!(self, position, |device| block_on(
                    device.register_read::<[u8; $len]>(address)
                ))?
                .map(|read| read.to_vec())
            };
        }
        let read = match bytes {
            1 => read!(1),
            2 => read!(2),
            4 => read!(4),
            8 => read!(8),
            other => return Err(MailboxError::Bus(format!("a register read of {other} bytes"))),
        };
        read.map_err(mailbox_error)
    }

    fn register_write(&mut self, position: u16, address: u16, data: &[u8]) -> Result<(), MailboxError> {
        macro_rules! write {
            ($len:literal) => {{
                let value: [u8; $len] = data.try_into().expect("matched on the length");
                with_device!(self, position, |device| block_on(
                    device.register_write(address, value)
                ))?
                .map(drop)
            }};
        }
        let written = match data.len() {
            1 => write!(1),
            2 => write!(2),
            4 => write!(4),
            8 => write!(8),
            other => return Err(MailboxError::Bus(format!("a register write of {other} bytes"))),
        };
        written.map_err(mailbox_error)
    }

    fn sdo_write(
        &mut self,
        position: u16,
        index: u16,
        sub: u8,
        data: &[u8],
    ) -> Result<(), MailboxError> {
        with_device!(self, position, |device| block_on(
            device.sdo_write(index, sub, data)
        ))?
        .map_err(mailbox_error)
    }
}

fn error(error: ethercrab::error::Error) -> BusError {
    BusError(error.to_string())
}

/// What a transfer outside the cycle failed on: the device's own refusal by its code, and any
/// other error in EtherCrab's words.
fn mailbox_error(error: ethercrab::error::Error) -> MailboxError {
    use ethercrab::error::{Error, MailboxError as OfTheMailbox};
    match error {
        Error::Mailbox(OfTheMailbox::Aborted { code, .. }) => MailboxError::Abort(code.into()),
        other => MailboxError::Bus(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::{MailboxError, group_index, mailbox_error};
    use ethercrab::error::{Error, MailboxError as OfTheMailbox, TimeoutError};

    #[test]
    fn a_declared_device_s_group_index_counts_the_declared_devices_before_it() {
        let declared = [3, 8];
        assert_eq!(group_index(&declared, 3), Some(0));
        assert_eq!(group_index(&declared, 8), Some(1));
    }

    #[test]
    fn an_undeclared_device_has_no_group_index() {
        assert_eq!(group_index(&[3, 8], 5), None);
    }

    #[test]
    fn a_device_s_refusal_of_a_transfer_is_an_abort_with_the_device_s_own_code() {
        // One EtherCrab has a name for, and one it does not know.
        for code in [0x0602_0000_u32, 0x1234_5678] {
            let refused = OfTheMailbox::Aborted { code: code.into(), address: 0x6099, sub_index: 1 };
            assert_eq!(mailbox_error(Error::Mailbox(refused)), MailboxError::Abort(code));
        }
    }

    #[test]
    fn an_error_that_is_no_refusal_of_the_device_is_an_error_of_the_bus() {
        let no_mailbox = Error::Mailbox(OfTheMailbox::NoReadMailbox);
        for error in [no_mailbox, Error::Timeout(TimeoutError::Pdu)] {
            assert!(matches!(mailbox_error(error), MailboxError::Bus(_)), "{error:?}");
        }
    }

    // The bus is opened once per process, so no other test of this one opens it.
    #[test]
    #[cfg(unix)]
    fn an_interface_that_cannot_be_opened_is_an_error_that_names_it() {
        let opened = super::EthercrabBus::open("no-such-if", None);
        let error = opened.err().expect("there is no such interface");
        assert!(error.to_string().contains("no-such-if"), "{error}");
    }

    /// A priority low enough to leave the computer's own realtime threads alone.
    #[cfg(target_os = "linux")]
    const PRIORITY: i32 = 10;

    // async-io's thread is one per process and is never ended, so each of the two tests below
    // needs a process in which the other has not run: name one of them to the test binary.

    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "needs CAP_SYS_NICE and a process of its own: run the test binary through ethercat-launch with this test's name"]
    fn async_io_s_thread_started_at_a_priority_runs_under_a_realtime_policy_at_it() {
        assert_eq!(super::async_io_thread_at(PRIORITY), Ok(()));
    }

    #[test]
    #[cfg(target_os = "linux")]
    #[ignore = "needs CAP_SYS_NICE and a process of its own: run the test binary through ethercat-launch with this test's name"]
    fn a_process_that_used_async_io_before_is_refused() {
        super::block_on(async {});
        let error = super::async_io_thread_at(PRIORITY).expect_err("refused");
        assert!(error.contains(super::ASYNC_IO_THREAD), "{error}");
    }
}
