//! A drive's objects at the start: the settings an axis needs, as rows that each say what becomes
//! of the start where the drive refuses them.

use ethercat_realtime::Startup;
use ethercrab_wire::{EtherCrabWireRead, EtherCrabWireWriteSized};
use tracing::Level;

pub(crate) fn write<T: EtherCrabWireWriteSized>(
    bus: &mut dyn Startup,
    index: u16,
    sub: u8,
    value: T,
) -> Result<(), String> {
    write_bytes(bus, index, sub, value.pack().as_ref())
}

fn write_bytes(bus: &mut dyn Startup, index: u16, sub: u8, bytes: &[u8]) -> Result<(), String> {
    let written = bus.sdo_write(index, sub, bytes);
    written.map_err(|error| format!("writing {index:#06x}:{sub:02x} = {bytes:02x?}: {error}"))
}

pub(crate) fn read<T: EtherCrabWireRead>(bus: &mut dyn Startup, index: u16, sub: u8) -> Result<T, String> {
    let bytes = bus.sdo_read(index, sub).map_err(|error| format!("reading {index:#06x}:{sub:02x}: {error}"))?;
    T::unpack_from_slice(&bytes).map_err(|error| format!("{index:#06x}:{sub:02x} holds {bytes:02x?}: {error:?}"))
}

/// What becomes of the start where the drive refuses a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IfRefused {
    StopsTheStart,
    IsLogged,
    /// The setting is read back, and the axis accepts no motion without it: it stays readable.
    BlocksMotion,
}

/// One object an axis needs, and its value.
#[derive(Debug, Clone)]
pub(crate) struct Setting {
    index: u16,
    sub: u8,
    bytes: Vec<u8>,
    if_refused: IfRefused,
    what: &'static str,
}

pub(crate) fn setting<T: EtherCrabWireWriteSized>(index: u16, sub: u8, value: T, what: &'static str) -> Setting {
    Setting { index, sub, bytes: value.pack().as_ref().to_vec(), if_refused: IfRefused::StopsTheStart, what }
}

impl Setting {
    pub fn or(mut self, if_refused: IfRefused) -> Setting {
        self.if_refused = if_refused;
        self
    }

    /// The setting on axis `axis`, counted from 0, of an object every axis has its own copy of.
    pub fn of_axis(mut self, axis: usize) -> Setting {
        self.index += axis as u16 * crate::process_data::AXIS_OBJECTS;
        self
    }

    pub fn write(&self, bus: &mut dyn Startup) -> Result<(), String> {
        let written = write_bytes(bus, self.index, self.sub, &self.bytes);
        match written {
            Err(error) if self.if_refused == IfRefused::StopsTheStart => Err(format!("{}: {error}", self.what)),
            Err(error) => {
                bus.log(Level::WARN, format_args!("{}: {error}", self.what));
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// Whether the drive holds the setting's value.
    pub fn held(&self, bus: &mut dyn Startup) -> Result<bool, String> {
        let held = bus.sdo_read(self.index, self.sub);
        held.map(|held| held == self.bytes).map_err(|error| format!("{}: {error}", self.what))
    }

    /// Whether the drive holds the setting, where motion relies on it.
    pub fn holds(&self, bus: &mut dyn Startup) -> bool {
        if self.if_refused != IfRefused::BlocksMotion {
            return true;
        }
        let held = self.held(bus);
        if held != Ok(true) {
            let bytes = &self.bytes;
            bus.log(
                Level::ERROR,
                format_args!(
                    "motion blocked, {} {:#06x}:{:02x} = {:02x?}: {held:?}",
                    self.what, self.index, self.sub, bytes
                ),
            );
        }
        held == Ok(true)
    }
}

/// Writes every setting, then reads back the ones motion relies on: whether they all hold.
pub(crate) fn write_all(bus: &mut dyn Startup, settings: &[Setting]) -> Result<bool, String> {
    settings.iter().try_for_each(|setting| setting.write(bus))?;
    Ok(settings.iter().fold(true, |all, setting| setting.holds(bus) && all))
}
