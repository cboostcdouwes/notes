//! The real ring, through EtherCrab. Nothing outside this file names an EtherCrab type.
//!
//! EtherCrab is async. Its futures run on the calling thread with `async_io::block_on`, which
//! also drives the timers EtherCrab uses for its timeouts; frames go through a TX/RX thread of
//! their own. The process image lives in one group sized by the constants below.

use crate::bus::{Bus, BusError, BusMailbox, ExchangeError, Identity, MailboxError};
use async_io::block_on;
use ethercrab::subdevice_group::{Op, PreOp, PreOpPdi, SafeOp};
use ethercrab::{
    DefaultLock, MainDevice, MainDeviceConfig, PduStorage, SubDeviceGroup, Timeouts,
    std::ethercat_now,
};
use std::sync::Arc;
use std::time::Duration;

/// Devices on the ring. A power of two.
const MAX_SUBDEVICES: usize = 16;
const MAX_FRAMES: usize = 16;
const MAX_PDU_DATA: usize = PduStorage::element_size(1100);
/// Bytes of process data for the whole ring.
const PDI_LEN: usize = 128;
/// Bytes one mailbox read returns at most.
const MAX_SDO_LEN: usize = 64;

static PDU_STORAGE: PduStorage<MAX_FRAMES, MAX_PDU_DATA> = PduStorage::new();

type GroupIn<State> = SubDeviceGroup<MAX_SUBDEVICES, PDI_LEN, DefaultLock, State>;
type OpGroup = GroupIn<Op>;

/// The ring's group in the state the start-up has reached.
#[derive(Clone)]
enum Group {
    Undiscovered,
    PreOp(Arc<GroupIn<PreOp>>),
    /// PRE-OP with the process image laid out.
    Mapped(Arc<GroupIn<PreOpPdi>>),
    SafeOp(Arc<GroupIn<SafeOp>>),
    Op(Arc<OpGroup>),
}

/// Runs `$body` on the device at `$position`, whatever state the group is in.
macro_rules! with_device {
    ($bus:expr, $position:expr, |$device:ident| $body:expr) => {{
        let position = usize::from($position);
        match &$bus.group {
            Group::Undiscovered => Err(MailboxError::NoSuchDevice),
            Group::PreOp(group) => group
                .subdevice($bus.main, position)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
            Group::Mapped(group) => group
                .subdevice($bus.main, position)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
            Group::SafeOp(group) => group
                .subdevice($bus.main, position)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
            Group::Op(group) => group
                .subdevice($bus.main, position)
                .map_err(|_| MailboxError::NoSuchDevice)
                .map(|$device| $body),
        }
    }};
}

/// Takes the group out of its `Arc` for a state change. The mailbox is handed out only in OP.
fn sole<T>(group: Arc<T>) -> T {
    Arc::into_inner(group).unwrap_or_else(|| panic!("the group is shared before the ring is in OP"))
}

pub struct EthercrabBus {
    main: &'static MainDevice<'static>,
    group: Group,
}

pub struct EthercrabMailbox {
    main: &'static MainDevice<'static>,
    group: Group,
}

impl EthercrabBus {
    /// Opens the network interface and starts the TX/RX thread. Once per process: the PDU
    /// storage is static.
    pub fn open(interface: &str) -> Result<EthercrabBus, BusError> {
        let (tx, rx, pdu_loop) = PDU_STORAGE
            .try_split()
            .map_err(|_| BusError("the EtherCrab bus can be opened once per process".into()))?;
        let timeouts = Timeouts {
            wait_loop_delay: Duration::from_millis(2),
            mailbox_response: Duration::from_millis(1000),
            ..Default::default()
        };
        let main: &'static MainDevice<'static> = Box::leak(Box::new(MainDevice::new(
            pdu_loop,
            timeouts,
            MainDeviceConfig::default(),
        )));

        let interface = interface.to_owned();
        std::thread::Builder::new()
            .name("ethercat-txrx".into())
            .spawn(move || {
                #[cfg(target_os = "linux")]
                let result = ethercrab::std::tx_rx_task_io_uring(&interface, tx, rx).map(drop);
                #[cfg(target_os = "windows")]
                let result = ethercrab::std::tx_rx_task_blocking(
                    &interface,
                    tx,
                    rx,
                    ethercrab::std::TxRxTaskConfig { spinloop: false },
                )
                .map(drop);
                // Ending this thread stops frames; the cycle sees failed exchanges and reports them.
                if let Err(error) = result {
                    log::error!("EtherCAT TX/RX on {interface} ended: {error}");
                }
            })
            .map_err(|error| BusError(format!("spawning the TX/RX thread: {error}")))?;
        Ok(EthercrabBus {
            main,
            group: Group::Undiscovered,
        })
    }

    fn op(&self) -> &OpGroup {
        match &self.group {
            Group::Op(group) => group,
            _ => panic!("process data access before the ring is operational"),
        }
    }
}

impl Bus for EthercrabBus {
    type Mailbox = EthercrabMailbox;

    fn discover(&mut self) -> Result<Vec<Identity>, BusError> {
        let group = block_on(
            self.main
                .init_single_group::<MAX_SUBDEVICES, PDI_LEN>(ethercat_now),
        )
        .map_err(error)?;
        let identities = group
            .iter(self.main)
            .map(|device| {
                let identity = device.identity();
                Identity {
                    name: device.name().to_owned(),
                    vendor: identity.vendor_id,
                    product: identity.product_id,
                    revision: identity.revision,
                }
            })
            .collect();
        self.group = Group::PreOp(Arc::new(group));
        Ok(identities)
    }

    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        with_device!(self, position, |device| block_on(
            device.sdo_read::<heapless::Vec<u8, MAX_SDO_LEN>>(index, sub)
        ))?
        .map(|bytes| bytes.to_vec())
        .map_err(|error| MailboxError::Bus(error.to_string()))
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
        .map_err(|error| MailboxError::Bus(error.to_string()))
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
        let group = block_on(async {
            // Feeds the SyncManager watchdogs before the switch to OP.
            group.tx_rx(self.main).await?;
            group.into_op(self.main).await
        })
        .map_err(error)?;
        self.group = Group::Op(Arc::new(group));
        Ok(())
    }

    fn image_sizes(&self, position: u16) -> (usize, usize) {
        let position = usize::from(position);
        macro_rules! sizes {
            ($group:expr) => {{
                let device = $group
                    .subdevice(self.main, position)
                    .expect("the topology check covers every position");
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
        // TODO before the rig: also check the working counter against its expected value, as
        // the 0.0.5 server's exchange integrity check does; `all_op` alone misses a device that
        // stays in OP but didn't process the frame.
        if !response.all_op() {
            return Err(ExchangeError::Incomplete);
        }
        Ok(())
    }

    fn read_inputs(&mut self, position: u16, into: &mut [u8]) {
        let device = self
            .op()
            .subdevice(self.main, usize::from(position))
            .expect("the topology check covers every position");
        into.copy_from_slice(&device.inputs_raw());
    }

    fn write_outputs(&mut self, position: u16, from: &[u8]) {
        let device = self
            .op()
            .subdevice(self.main, usize::from(position))
            .expect("the topology check covers every position");
        device.outputs_raw_mut().copy_from_slice(from);
    }

    fn mailbox(&self) -> EthercrabMailbox {
        EthercrabMailbox {
            main: self.main,
            group: self.group.clone(),
        }
    }
}

impl BusMailbox for EthercrabMailbox {
    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        with_device!(self, position, |device| block_on(
            device.sdo_read::<heapless::Vec<u8, MAX_SDO_LEN>>(index, sub)
        ))?
        .map(|bytes| bytes.to_vec())
        .map_err(|error| MailboxError::Bus(error.to_string()))
    }
}

fn error(error: ethercrab::error::Error) -> BusError {
    BusError(error.to_string())
}
