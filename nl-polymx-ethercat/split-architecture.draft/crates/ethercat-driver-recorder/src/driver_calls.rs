//! What a device's driver is called with, and the text of it: one line per call.
//!
//! The words of a line are parted by single spaces: the driver, the call, what it was given and,
//! after `->`, what came of it. Bytes are hex in the order they travel, `-` for none.

use ethercat_port::{AxisCommand, Direction, Reason, Value};
use ethercat_realtime::{BusError, Local, MailboxError, Moment, MoveRates, SdoError};
use std::fmt::{self, Write};

/// The most bytes of a process image or an SDO's answer that one call holds without allocating.
const BYTES: usize = 64;

#[derive(Debug, Clone, Copy)]
pub struct Bytes {
    len: u8,
    bytes: [u8; BYTES],
}

impl Bytes {
    /// `None` for more than a call holds.
    pub fn of(from: &[u8]) -> Option<Bytes> {
        let mut bytes = [0; BYTES];
        bytes.get_mut(..from.len())?.copy_from_slice(from);
        Some(Bytes { len: from.len() as u8, bytes })
    }
}

/// One call. Those of a set-up of the ring allocate, those of a period do not.
#[derive(Debug, Clone)]
pub enum Call {
    /// The set-up of the ring got to this moment. At [`Moment::PreOp`] the driver is a new copy.
    Startup(Moment),
    /// What the driver asked for during the set-up, up to `StartupEnds`.
    ImageSizes(usize, usize),
    SdoRead {
        index: u16,
        sub: u8,
        answer: Result<Vec<u8>, MailboxError>,
    },
    SdoWrite {
        index: u16,
        sub: u8,
        data: Vec<u8>,
        answer: Result<(), MailboxError>,
    },
    RegisterWrite {
        address: u16,
        data: Vec<u8>,
        answer: Result<(), BusError>,
    },
    StartupEnds(Result<(), String>),
    Decode {
        period: u64,
        inputs: Bytes,
    },
    SdoDone {
        period: u64,
        index: u16,
        sub: u8,
        answer: Result<Bytes, SdoError>,
    },
    Apply {
        period: u64,
        target: Local,
        value: Value,
        rates: Option<MoveRates>,
        answer: Result<(), Reason>,
    },
    /// Ends the driver's part of a period.
    Encode(Bytes),
}

pub fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".into();
    }
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

pub fn bytes_of(hex: &str) -> Option<Vec<u8>> {
    if hex == "-" {
        return Some(Vec::new());
    }
    if !hex.is_ascii() || hex.len() % 2 != 0 {
        return None;
    }
    (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).ok()).collect()
}

/// What came of a call as one text without line breaks.
pub fn answer<T: fmt::Debug, E: fmt::Debug>(answer: &Result<T, E>) -> String {
    match answer {
        Ok(_) => "ok".into(),
        Err(error) => format!("{error:?}"),
    }
}

/// A command as the words of a line. `None` for a value no command has.
pub fn command(value: &Value) -> Option<String> {
    let direction = |direction: &Option<Direction>| match direction {
        None => "any",
        Some(Direction::Shortest) => "shortest",
        Some(Direction::Positive) => "positive",
        Some(Direction::Negative) => "negative",
    };
    Some(match value {
        Value::Boolean(level) => format!("boolean {level}"),
        Value::Integer(number) => format!("integer {number}"),
        Value::Float(Some(number)) => format!("float {number:?}"),
        Value::AxisCommand(command) => match command {
            AxisCommand::Enable => "enable".into(),
            AxisCommand::Disable => "disable".into(),
            AxisCommand::Home => "home".into(),
            AxisCommand::MoveTo { position, direction: way } => {
                format!("move-to {position:?} {}", direction(way))
            }
            AxisCommand::MoveBy { distance } => format!("move-by {distance:?}"),
            AxisCommand::Speed { speed } => format!("speed {speed:?}"),
            AxisCommand::Torque { torque } => format!("torque {torque:?}"),
            AxisCommand::Stop => "stop".into(),
            AxisCommand::Hold => "hold".into(),
            AxisCommand::Resume => "resume".into(),
            AxisCommand::ResetFault => "reset-fault".into(),
        },
        Value::Float(None) | Value::Axis(_) => return None,
    })
}

/// The command [`command`] made these words of.
pub fn command_of(words: &[&str]) -> Option<Value> {
    let amount = |word: &str| word.parse().ok();
    let axis = |command| Some(Value::AxisCommand(command));
    match *words {
        ["boolean", level] => Some(Value::Boolean(level.parse().ok()?)),
        ["integer", number] => Some(Value::Integer(number.parse().ok()?)),
        ["float", number] => Some(Value::Float(Some(amount(number)?))),
        ["enable"] => axis(AxisCommand::Enable),
        ["disable"] => axis(AxisCommand::Disable),
        ["home"] => axis(AxisCommand::Home),
        ["move-to", position, way] => axis(AxisCommand::MoveTo {
            position: amount(position)?,
            direction: match way {
                "any" => None,
                "shortest" => Some(Direction::Shortest),
                "positive" => Some(Direction::Positive),
                "negative" => Some(Direction::Negative),
                _ => return None,
            },
        }),
        ["move-by", distance] => axis(AxisCommand::MoveBy { distance: amount(distance)? }),
        ["speed", speed] => axis(AxisCommand::Speed { speed: amount(speed)? }),
        ["torque", torque] => axis(AxisCommand::Torque { torque: amount(torque)? }),
        ["stop"] => axis(AxisCommand::Stop),
        ["hold"] => axis(AxisCommand::Hold),
        ["resume"] => axis(AxisCommand::Resume),
        ["reset-fault"] => axis(AxisCommand::ResetFault),
        _ => None,
    }
}

impl fmt::Display for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex(&self.bytes[..usize::from(self.len)]))
    }
}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Call::Startup(moment) => write!(f, "startup {moment:?}"),
            Call::ImageSizes(inputs, outputs) => write!(f, "image-sizes -> {inputs} {outputs}"),
            Call::SdoRead { index, sub, answer } => {
                write!(f, "sdo-read {index:04x} {sub:02x} -> ")?;
                match answer {
                    Ok(bytes) => write!(f, "ok {}", hex(bytes)),
                    Err(MailboxError::Abort(code)) => write!(f, "abort {code:08x}"),
                    Err(error) => write!(f, "{error:?}"),
                }
            }
            Call::SdoWrite { index, sub, data, answer: came } => {
                write!(f, "sdo-write {index:04x} {sub:02x} {} -> ", hex(data))?;
                match came {
                    Err(MailboxError::Abort(code)) => write!(f, "abort {code:08x}"),
                    came => f.write_str(&answer(came)),
                }
            }
            Call::RegisterWrite { address, data, answer: came } => {
                write!(f, "register-write {address:04x} {} -> {}", hex(data), answer(came))
            }
            Call::StartupEnds(came) => write!(f, "startup-ends -> {}", answer(came)),
            Call::Decode { period, inputs } => write!(f, "decode {period} {inputs}"),
            Call::SdoDone { period, index, sub, answer } => {
                write!(f, "sdo-done {period} {index:04x} {sub:02x} -> ")?;
                match answer {
                    Ok(bytes) => write!(f, "ok {bytes}"),
                    Err(SdoError::Abort(code)) => write!(f, "abort {code:08x}"),
                    Err(SdoError::TooLong) => f.write_str("too-long"),
                    Err(SdoError::Bus) => f.write_str("bus"),
                }
            }
            Call::Apply { period, target, value, rates, answer: came } => {
                write!(f, "apply {period} {target} ")?;
                match rates {
                    Some(rates) => write!(f, "{} {} ", rates.speed, rates.acceleration)?,
                    None => f.write_str("- - ")?,
                }
                match command(value) {
                    Some(words) => f.write_str(&words)?,
                    None => write!(f, "{value:?}")?,
                }
                write!(f, " -> {}", answer(came))
            }
            Call::Encode(outputs) => write!(f, "encode {outputs}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_a_driver_got_is_replayed_as_it_was() {
        let integers = [i64::MIN, -1, 0, i64::MAX].map(Value::Integer);
        let floats = [-0.1, 0.0, 40.0, f64::MAX].map(|number| Value::Float(Some(number)));
        for value in integers.into_iter().chain(floats).chain([true, false].map(Value::Boolean)) {
            let recorded = command(&value).unwrap();
            let words: Vec<&str> = recorded.split(' ').collect();
            assert_eq!(command_of(&words), Some(value), "{recorded}");
        }
    }
}
