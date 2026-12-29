//! The real ring, through EtherCrab. Nothing outside this file names an EtherCrab type.
//!
//! EtherCrab is async. Its futures run on the calling thread with `async_io::block_on`, which
//! also drives the timers EtherCrab uses for its timeouts; frames go through a TX/RX thread of
//! their own. The declared devices and their process image live in one group. Every other
//! device is put in a second group that is never taken out of PRE-OP. Both groups hold as many
//! devices as the bus's type says.

use super::{
    Bus, BusError, BusMailbox, DEFAULT_MAX_DEVICES, ExchangeError, Identity, MailboxError, PDI_LEN,
};
use async_io::block_on;
use ethercrab::subdevice_group::{Op, PreOp, PreOpPdi, SafeOp};
use ethercrab::{
    DefaultLock, MainDevice, MainDeviceConfig, PduStorage, SubDeviceGroup, Timeouts,
    std::ethercat_now,
};
use std::sync::Arc;
use std::time::Duration;

const MAX_FRAMES: usize = 16;
const MAX_PDU_DATA: usize = PduStorage::element_size(1100);
/// Bytes one mailbox read returns at most.
const MAX_SDO_LEN: usize = 64;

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

/// Takes the group out of its `Arc` for a state change. The mailbox is handed out only in OP.
fn sole<T>(group: Arc<T>) -> T {
    Arc::into_inner(group).unwrap_or_else(|| panic!("the group is shared before the ring is in OP"))
}

/// The real ring, for up to `MAX_DEVICES` devices on it, declared or not. A power of two.
pub struct EthercrabBus<const MAX_DEVICES: usize = DEFAULT_MAX_DEVICES> {
    main: &'static MainDevice<'static>,
    group: Group<MAX_DEVICES>,
    indexes: Indexes,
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
    /// thread runs at it too, since every exchange waits for that thread.
    pub fn with_max_devices(
        interface: &str,
        priority: Option<i32>,
    ) -> Result<EthercrabBus<MAX_DEVICES>, BusError> {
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
        crate::runtime::priority::spawn_realtime("ethercat-txrx", priority, move || {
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
        .map_err(BusError)?;
        Ok(EthercrabBus {
            main,
            group: Group::Undiscovered,
            indexes: Vec::new(),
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
    fn sdo_read(&mut self, position: u16, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        with_device!(self, position, |device| block_on(
            device.sdo_read::<heapless::Vec<u8, MAX_SDO_LEN>>(index, sub)
        ))?
        .map(|bytes| bytes.to_vec())
        .map_err(|error| MailboxError::Bus(error.to_string()))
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
        read.map_err(|error| MailboxError::Bus(error.to_string()))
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
        written.map_err(|error| MailboxError::Bus(error.to_string()))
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
}

fn error(error: ethercrab::error::Error) -> BusError {
    BusError(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::group_index;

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
}
