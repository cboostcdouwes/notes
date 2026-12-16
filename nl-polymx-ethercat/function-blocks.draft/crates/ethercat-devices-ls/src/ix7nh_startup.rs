//! Conditional startup writes. 0x240E enables individual saving on the iX7NH only.
//! Live SDO reads cannot distinguish saved and active values from pending RAM values.
//! Ported from 0.0.5's `drivers/ix7nh_startup.rs`.

use ethercat_realtime::Startup;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SdoKind {
    U8,
    U16,
    U32,
    I8,
    I16,
    I32,
}

/// One row of the model's profile: an object written once at startup.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SdoWrite {
    pub index: u16,
    pub subindex: u8,
    pub kind: SdoKind,
    pub value: i64,
    /// Save a changed value individually through 0x240E.
    #[serde(default)]
    pub persist: bool,
    /// The saved value only becomes active after drive power-on.
    #[serde(default)]
    pub power_cycle: bool,
    pub note: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ApplyResult {
    Unchanged,
    Changed,
}

pub fn read(bus: &mut dyn Startup, index: u16, sub: u8, kind: SdoKind) -> Result<i64, String> {
    let bytes = bus.sdo_read(index, sub).map_err(|e| e.to_string())?;
    let short = || format!("{} bytes where {kind:?} was expected", bytes.len());
    Ok(match kind {
        SdoKind::U8 => i64::from(*bytes.first().ok_or_else(short)?),
        SdoKind::I8 => i64::from(*bytes.first().ok_or_else(short)? as i8),
        SdoKind::U16 => i64::from(u16::from_le_bytes(bytes[..].try_into().map_err(|_| short())?)),
        SdoKind::I16 => i64::from(i16::from_le_bytes(bytes[..].try_into().map_err(|_| short())?)),
        SdoKind::U32 => i64::from(u32::from_le_bytes(bytes[..].try_into().map_err(|_| short())?)),
        SdoKind::I32 => i64::from(i32::from_le_bytes(bytes[..].try_into().map_err(|_| short())?)),
    })
}

pub fn write(
    bus: &mut dyn Startup,
    index: u16,
    sub: u8,
    kind: SdoKind,
    value: i64,
) -> Result<(), String> {
    let result = match kind {
        SdoKind::U8 => bus.sdo_write(index, sub, &(value as u8).to_le_bytes()),
        SdoKind::I8 => bus.sdo_write(index, sub, &(value as i8).to_le_bytes()),
        SdoKind::U16 => bus.sdo_write(index, sub, &(value as u16).to_le_bytes()),
        SdoKind::I16 => bus.sdo_write(index, sub, &(value as i16).to_le_bytes()),
        SdoKind::U32 => bus.sdo_write(index, sub, &(value as u32).to_le_bytes()),
        SdoKind::I32 => bus.sdo_write(index, sub, &(value as i32).to_le_bytes()),
    };
    result.map_err(|e| e.to_string())
}

fn save_mode(bus: &mut dyn Startup, value: i64) -> Result<(), String> {
    write(bus, 0x240E, 0, SdoKind::U16, value)
        .map_err(|e| format!("set individual saving to {value}: {e}"))?;
    let actual = read(bus, 0x240E, 0, SdoKind::U16)
        .map_err(|e| format!("read individual saving: {e}"))?;
    if actual != value {
        return Err(format!("individual saving reads {actual}, expected {value}"));
    }
    Ok(())
}

fn write_verified(bus: &mut dyn Startup, setting: &SdoWrite) -> Result<(), String> {
    write(bus, setting.index, setting.subindex, setting.kind, setting.value)
        .map_err(|e| format!("write: {e}"))?;
    let actual = read(bus, setting.index, setting.subindex, setting.kind)
        .map_err(|e| format!("readback: {e}"))?;
    if actual != setting.value {
        return Err(format!("readback {actual}, expected {}", setting.value));
    }
    Ok(())
}

/// Reads precede writes; a persistent row is saved individually, never by a bulk save.
pub fn apply(bus: &mut dyn Startup, setting: &SdoWrite) -> Result<ApplyResult, String> {
    let current = read(bus, setting.index, setting.subindex, setting.kind)
        .map_err(|e| format!("initial read failed; no write attempted: {e}"))?;
    if current == setting.value {
        return Ok(ApplyResult::Unchanged);
    }
    if !setting.persist {
        write_verified(bus, setting)?;
        return Ok(ApplyResult::Changed);
    }

    // Always try to turn saving off, including when enabling or writing failed.
    // No unrelated startup write may run while individual saving is enabled.
    let result = save_mode(bus, 1).and_then(|()| write_verified(bus, setting));
    let cleanup = save_mode(bus, 0);
    match (result, cleanup) {
        (Ok(()), Ok(())) => Ok(ApplyResult::Changed),
        (Err(error), Ok(())) => Err(error),
        (result, Err(error)) => Err(format!(
            "{result:?}; failed to disable individual saving: {error}"
        )),
    }
}
