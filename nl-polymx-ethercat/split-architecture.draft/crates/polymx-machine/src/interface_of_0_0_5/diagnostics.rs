//! `Diagnostics.Diagnostics`: values of a device's EtherCAT controller and, for the sled's drive,
//! of its object dictionary, read outside the cycle.

use super::al_status_texts::text_of;
use super::machine::{MachineOf005, Signal, SignalUse};
use super::proto::diagnostics::diagnostics_server::Diagnostics;
use super::proto::diagnostics::{
    Collector, CollectorState, Device, DeviceList, Empty, ReadRequest, Section, Snapshot, Status as SectionStatus, Value,
};
use crate::SLED;
use ethercat_machine_file::Machine;
use ethercat_port::{Description, Mailbox, MailboxError, TargetKind, Transfer};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{Semaphore, oneshot};
use tonic::{Request, Response, Status};

/// How a value that was read is written out. Numbers are little-endian.
#[derive(Debug, Clone, Copy)]
enum Written {
    Text,
    U16,
    U32,
    I16,
    I8,
    Hex16,
    Hex32,
    /// A code with a text of its own.
    AlStatusCode,
    /// Only as the bytes read.
    Not,
}

impl Written {
    /// `None` for bytes of another length than the value's.
    fn out(self, raw: &[u8]) -> Option<String> {
        let half = || raw.try_into().ok();
        let word = || raw.try_into().ok();
        Some(match self {
            Written::Text => String::from_utf8_lossy(raw).trim_end_matches('\0').to_owned(),
            Written::U16 => u16::from_le_bytes(half()?).to_string(),
            Written::U32 => u32::from_le_bytes(word()?).to_string(),
            Written::I16 => i16::from_le_bytes(half()?).to_string(),
            Written::I8 => i8::from_le_bytes(raw.try_into().ok()?).to_string(),
            Written::Hex16 => format!("0x{:04x}", u16::from_le_bytes(half()?)),
            Written::Hex32 => format!("0x{:08x}", u32::from_le_bytes(word()?)),
            Written::AlStatusCode => {
                let code = u16::from_le_bytes(half()?);
                text_of(code).map_or_else(|| format!("Unknown EtherCAT AL code {code:#06X}"), str::to_owned)
            }
            Written::Not => String::new(),
        })
    }
}

/// One value of a section of registers: its name, address, length and how it is written out.
type Register = (&'static str, u16, usize, Written);

/// The sections every device has: registers of its EtherCAT controller (ETG.1000.4, the
/// register description).
const REGISTER_SECTIONS: [(&str, &[Register]); 2] = [
    (
        "ethercat.al",
        &[("al_status", 0x0130, 2, Written::Not), ("al_status_code", 0x0134, 2, Written::AlStatusCode)],
    ),
    (
        "ethercat.link",
        &[
            ("dl_status", 0x0110, 2, Written::Not),
            ("receive_error_counters", 0x0300, 14, Written::Not),
            ("lost_link_counters", 0x0310, 4, Written::Not),
        ],
    ),
];

/// The sections of the sled's drive: one object each, at subindex 0.
const DRIVE_SECTIONS: [(&str, u16, Written); 25] = [
    ("ix7nh.hardware-version", 0x1009, Written::Text),
    ("ix7nh.software-version", 0x100A, Written::Text),
    ("ix7nh.fpga-version", 0x2611, Written::Text),
    ("ix7nh.bootloader-version", 0x2613, Written::Text),
    ("ix7nh.warning-code", 0x2614, Written::U16),
    ("ix7nh.dc-link-voltage", 0x2605, Written::U16),
    ("ix7nh.digital-inputs", 0x60FD, Written::Hex32),
    ("ix7nh.di1-assignment", 0x2200, Written::U16),
    ("ix7nh.di2-assignment", 0x2201, Written::U16),
    ("ix7nh.di3-assignment", 0x2202, Written::U16),
    ("ix7nh.di4-assignment", 0x2203, Written::U16),
    ("ix7nh.di5-assignment", 0x2204, Written::U16),
    ("ix7nh.di6-assignment", 0x2205, Written::U16),
    ("ix7nh.display-selection", 0x2008, Written::U16),
    ("ix7nh.encoder-output-pulse", 0x2422, Written::U32),
    ("cia402.shutdown-option", 0x605B, Written::I16),
    ("cia402.disable-operation-option", 0x605C, Written::I16),
    ("cia402.controlword", 0x6040, Written::Hex16),
    ("cia402.statusword", 0x6041, Written::Hex16),
    ("cia402.error-code", 0x603F, Written::Hex16),
    ("cia402.quick-stop-option", 0x605A, Written::I16),
    ("cia402.halt-option", 0x605D, Written::I16),
    ("cia402.mode-display", 0x6061, Written::I8),
    ("cia402.profile-deceleration", 0x6084, Written::U32),
    ("cia402.quick-stop-deceleration", 0x6085, Written::U32),
];

/// The most sections a request names, and the longest name of one.
const MOST_SECTIONS: usize = 28;
const LONGEST_NAME: usize = 128;
/// How long a whole read may take, in milliseconds: at most, and where the request states 0.
const LONGEST_READ_MS: u32 = 1000;
const USUAL_READ_MS: u32 = 250;

/// The devices as 0.0.5's diagnostics list them, and the turn to read one.
pub(super) struct ReadDevices {
    /// By ring position.
    devices: Vec<Device>,
    /// One request reads at a time.
    reading: Semaphore,
}

/// What 0.0.5 collects by itself beside the cycle. Nothing here does.
fn collectors(is_drive: bool) -> Vec<Collector> {
    let collector = |name: &str, state: CollectorState, detail: &str| Collector {
        name: name.to_owned(),
        state: state.into(),
        last_successful_sample_ms: 0,
        stale: true,
        detail: detail.to_owned(),
    };
    let mut collectors = vec![collector(
        "ethercat.individual_availability",
        CollectorState::CollectorUnsupported,
        "the health of an individual terminal is not acquired",
    )];
    if is_drive {
        collectors.push(collector(
            "polymx.drive",
            CollectorState::CollectorDisabled,
            "this server keeps no history of the drive's faults",
        ));
    }
    collectors.push(collector(
        "vendor.diagnostics",
        CollectorState::CollectorUnsupported,
        "the vendors' events and warnings are not collected",
    ));
    collectors
}

impl ReadDevices {
    pub fn new(machine: &Description, file: &Machine, signals: &BTreeMap<String, Signal>) -> ReadDevices {
        let sled_on = machine.target(SLED).and_then(|sled| machine.targets[usize::from(sled)].device);
        let devices = (0..).zip(&machine.devices).map(|(position, found)| {
            let is_drive = sled_on == Some(position);
            let used_as = |used_as| {
                signals.values().any(|signal| signal.place.0 == position && signal.used_as == used_as)
            };
            let measures = machine.targets.iter().any(|target| {
                target.device == Some(position) && target.kind == TargetKind::Decimal && !target.writable && target.part_of.is_none()
            });
            let capabilities = [
                ("digital_input", used_as(SignalUse::Input)),
                ("digital_output", used_as(SignalUse::Output)),
                ("analog_output", used_as(SignalUse::PerMille)),
                ("distance_measurement", measures),
                ("axis_motion", is_drive),
            ];
            let has_signals = file.signals.iter().any(|signal| signal.device == position);
            let of_the_drive = DRIVE_SECTIONS.iter().filter(|_| is_drive).map(|(name, ..)| *name);
            let sections = REGISTER_SECTIONS.iter().map(|(name, _)| *name).chain(of_the_drive);
            Device {
                position: position.into(),
                name: found.name.clone(),
                vendor_id: found.vendor,
                product_id: found.product,
                revision: found.revision,
                // The description doesn't tell a simulated ring from a real one.
                simulated: false,
                sections: sections.map(str::to_owned).collect(),
                configured_origin: if has_signals { format!("ethercat/{position}") } else { String::new() },
                capabilities: capabilities.iter().filter(|(_, has)| *has).map(|(name, _)| (*name).to_owned()).collect(),
                collectors: collectors(is_drive),
            }
        });
        ReadDevices { devices: devices.collect(), reading: Semaphore::new(1) }
    }
}

async fn transferred(mailbox: &Mailbox, device: u16, transfer: Transfer) -> Result<Vec<u8>, MailboxError> {
    let (answered, answer) = oneshot::channel();
    // A read whose time was up has no reader for the reply.
    mailbox.transfer(device, transfer, Box::new(move |reply| drop(answered.send(reply))))?;
    answer.await.unwrap_or(Err(MailboxError::Closed))
}

/// Reads the values of one section, or tells why it could not.
async fn values(mailbox: &Mailbox, device: u16, section: &str) -> Result<Vec<Value>, String> {
    let value = |name: String, at: u16, raw: Vec<u8>, written: Written| -> Result<Value, String> {
        let text = written.out(&raw).ok_or_else(|| format!("{name}: {} bytes are no such value", raw.len()))?;
        Ok(Value { name, register: at.into(), raw, text })
    };
    if let Some((_, index, written)) = DRIVE_SECTIONS.iter().find(|(name, ..)| *name == section) {
        let read = transferred(mailbox, device, Transfer::ReadObject { index: *index, sub: 0 }).await;
        let raw = read.map_err(|error| format!("SDO {index:#06x}:00: {error}"))?;
        return Ok(vec![value(format!("{index:#06x}:00"), *index, raw, *written)?]);
    }
    let registers = REGISTER_SECTIONS.iter().find(|(name, _)| *name == section).map_or(&[][..], |(_, all)| all);
    let mut values = Vec::new();
    for (name, address, bytes, written) in registers {
        let read = transferred(mailbox, device, Transfer::ReadRegisters { address: *address, bytes: *bytes }).await;
        let raw = read.map_err(|error| format!("register {address:#06X}: {error}"))?;
        values.push(value((*name).to_owned(), *address, raw, *written)?);
    }
    Ok(values)
}

fn unix_ms() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(now.as_millis()).unwrap_or(i64::MAX)
}

async fn section(mailbox: &Mailbox, device: &Device, position: u16, name: String) -> Section {
    if !device.sections.contains(&name) {
        return Section { name, status: SectionStatus::Unsupported.into(), ..Section::default() };
    }
    match values(mailbox, position, &name).await {
        Ok(values) => Section {
            name,
            status: SectionStatus::Ok.into(),
            values,
            detail: String::new(),
            sampled_at_ms: unix_ms(),
        },
        Err(detail) => Section { name, status: SectionStatus::Failed.into(), detail, ..Section::default() },
    }
}

#[tonic::async_trait]
impl Diagnostics for MachineOf005 {
    async fn list_devices(&self, _: Request<Empty>) -> Result<Response<DeviceList>, Status> {
        Ok(Response::new(DeviceList { devices: self.diagnostics.devices.clone() }))
    }

    async fn read(&self, request: Request<ReadRequest>) -> Result<Response<Snapshot>, Status> {
        let ReadRequest { device, sections, timeout_ms } = request.into_inner();
        let position = u16::try_from(device).map_err(|_| Status::invalid_argument("device position exceeds 65535"))?;
        let unnamed = sections.iter().any(|name| name.is_empty() || name.len() > LONGEST_NAME);
        if sections.len() > MOST_SECTIONS || unnamed || timeout_ms > LONGEST_READ_MS {
            return Err(Status::invalid_argument(format!(
                "at most {MOST_SECTIONS} sections, of names of 1 to {LONGEST_NAME} bytes, within {LONGEST_READ_MS} ms"
            )));
        }
        let device = self.diagnostics.devices.get(usize::from(position));
        let device = device.ok_or_else(|| Status::not_found("no device at that ring position"))?;
        let mut names = if sections.is_empty() { device.sections.clone() } else { sections };
        names.sort();
        names.dedup();
        let turn = self.diagnostics.reading.try_acquire();
        let _turn = turn.map_err(|_| Status::resource_exhausted("another diagnostic read is in progress"))?;
        let at_most = if timeout_ms == 0 { USUAL_READ_MS } else { timeout_ms };
        let read = async {
            let mut sections = Vec::new();
            for name in names {
                sections.push(section(self.clients.mailbox(), device, position, name).await);
            }
            sections
        };
        let sections = tokio::time::timeout(Duration::from_millis(at_most.into()), read).await;
        let sections = sections.map_err(|_| Status::deadline_exceeded("the diagnostic read took too long"))?;
        Ok(Response::new(Snapshot { device: Some(device.clone()), sections }))
    }
}
