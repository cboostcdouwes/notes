//! What the server keeps about each target, in one record from its declaration to the last
//! period: the configuration makes it, the start settles it, the cycle runs on it.

use crate::conversion::{AttachedConversion, AxisScale, SignalConversion, TORQUE_UNIT};
use crate::cycle::io::StatedLimits;
use crate::device::{AxisReading, DriveCommand, Local};
use crate::start::config::{AxisSetup, DisableWhileMoving};
use ethercat_port::{
    AxisCommand, AxisRefusal, AxisState, Limits, Origin, Quantity, Reading, Reason, TargetId, TargetInfo, TargetKind,
    Value, axis_part,
};

/// Who takes what is written to a target.
#[derive(Clone, Copy)]
pub(crate) enum Owner {
    /// The device in this slot, which has its own number for the target.
    Device { slot: usize, local: Local },
    /// The reading is the whole of it: a virtual signal, a setting of an axis, the cycle's own
    /// `exchange_failed`.
    Reading,
}

pub(crate) struct Target {
    /// As the description shows it.
    pub info: TargetInfo,
    pub owner: Owner,
    /// In the device's values. A converted target's is converted wherever it is read.
    pub reading: Reading,
    /// The value it starts with, in the device's values.
    pub starts_with: Value,
    /// The value the last change event or the description reported.
    pub reported: Value,
    /// Of an axis only its commands are converted, by its [`AxisRecord::scale`].
    pub conversion: Option<SignalConversion>,
    /// The limits its driver gets, in the device's values. A converted value is held to them.
    pub device_limits: Vec<(Quantity, Limits)>,
    /// For an axis, which only a device has.
    pub axis: Option<Box<AxisRecord>>,

    // What the configuration notes for the start.
    /// The limits the machine stated, in the unit the target is shown in. All of them hold.
    pub stated: Vec<(Quantity, StatedLimits)>,
    /// The machine attached a conversion.
    pub converted: bool,
}

/// Whether every quantity of a value is within the limits stated for it.
pub(crate) fn within(limits: &[(Quantity, Limits)], value: &Value) -> Result<(), Reason> {
    let stated_for = |quantity| limits.iter().filter(move |(of, _)| *of == quantity).map(|(_, limits)| limits);
    let mut within = true;
    match *value {
        Value::Integer(number) => within = stated_for(Quantity::Value).all(|limits| hold(limits, number)),
        _ => value.quantities(|quantity, amount| {
            within &= stated_for(quantity).all(|limits| limits.contains(amount));
        }),
    }
    match within {
        true => Ok(()),
        false => Err(Reason::OutOfRange),
    }
}

/// Whether limits hold an integer. An `f64` does not hold every `i64`, so the bounds are taken to
/// the nearest integers within them and the integer is compared as it is.
fn hold(limits: &Limits, number: i64) -> bool {
    let number = i128::from(number);
    // As an `i128` a whole `f64` is the same number, or one that is as far beyond every `i64`.
    let above_the_lowest = limits.min.is_none_or(|min| number >= min.ceil() as i128);
    let below_the_highest = limits.max.is_none_or(|max| number <= max.floor() as i128);
    above_the_lowest && below_the_highest
}

impl Target {
    /// A target that starts with `first`, in its owner's values.
    pub fn new(info: TargetInfo, first: Value, owner: Owner) -> Target {
        let known_from_the_start = info.origin == Origin::Virtual;
        Target {
            info,
            owner,
            reading: Reading { value: first, fresh_at: known_from_the_start.then_some(0) },
            starts_with: first,
            reported: first,
            conversion: None,
            device_limits: Vec::new(),
            axis: None,
            stated: Vec::new(),
            converted: false,
        }
    }

    pub fn is_of_a_device(&self) -> bool {
        matches!(self.owner, Owner::Device { .. })
    }

    /// Its value is the server's own state and so always known.
    pub fn is_always_known(&self) -> bool {
        self.info.origin == Origin::Virtual
    }

    /// Whether it is an axis that is to be switched off once it no longer moves, or no longer
    /// slows down.
    pub fn is_to_be_switched_off(&self) -> bool {
        self.axis.as_ref().is_some_and(|axis| axis.is_to_be_switched_off())
    }

    /// Attaches a conversion. It gives the target its unit, and makes a device's integer a float.
    pub fn convert(&mut self, conversion: AttachedConversion) {
        let unit = conversion.unit().map(str::to_owned);
        match (self.info.kind, conversion) {
            (TargetKind::Boolean, AttachedConversion::OfALevel(conversion)) => {
                self.conversion = Some(SignalConversion::Boolean(conversion));
            }
            (TargetKind::Integer, AttachedConversion::OfANumber(conversion)) => {
                self.conversion = Some(SignalConversion::Integer(conversion));
                self.info.kind = TargetKind::Float;
            }
            (TargetKind::Float, AttachedConversion::OfANumber(conversion)) => {
                self.conversion = Some(SignalConversion::Float(conversion));
            }
            (TargetKind::Axis, AttachedConversion::OfAnAxis(scale)) => {
                let axis = self.axis.as_mut().expect("an axis of a device has its record");
                axis.scale = AxisScale::counting(scale);
            }
            // The handle is of another kind than the target, and the start reports the handle.
            _ => return,
        }
        self.converted = true;
        self.info.unit = unit.or(self.info.unit.take());
    }

    /// A value of its owner, as function blocks and clients see it.
    pub fn converted_from_device(&self, value: Value) -> Value {
        self.conversion.as_ref().map_or(value, |conversion| conversion.from_device(value))
    }

    /// Its value as function blocks and clients see it.
    pub fn shown(&self) -> Value {
        self.converted_from_device(self.reading.value)
    }

    /// The limits the machine stated in numbers.
    pub fn stated_in_numbers(&self) -> Vec<(Quantity, Limits)> {
        let in_numbers = self.stated.iter().filter_map(|(quantity, stated)| match stated {
            StatedLimits::These(limits) => Some((*quantity, *limits)),
            StatedLimits::OfAnAxis(..) => None,
        });
        in_numbers.collect()
    }

    /// The limits of one quantity, as the description shows them.
    pub fn limits_of(&self, quantity: Quantity) -> Limits {
        let of = self.info.limits.iter().filter(|(of, _)| *of == quantity);
        of.fold(Limits::UNBOUNDED, |held, (_, limits)| held.within(*limits))
    }

    /// A value written to the target, as the target's owner takes it. A value the target does not
    /// take, and one that is not a finite number, is rejected, whoever gives it. A command its
    /// axis does not have is rejected, and so is a move with a direction, which is for a rotary
    /// axis. A value outside the target's limits is rejected, and so is one that is outside the
    /// limits of the target's driver once converted. A move by a distance is held to the
    /// positions a move to where it ends is held to.
    pub fn to_device(&self, value: Value) -> Result<Value, Reason> {
        if !self.info.kind.takes(&value) {
            return Err(Reason::WrongValueKind);
        }
        if !value.is_finite() {
            return Err(Reason::OutOfRange);
        }
        if let Value::AxisCommand(command) = &value
            && command.feature().is_some_and(|feature| !self.info.features.contains(&feature))
        {
            return Err(Reason::NoSuchCommand);
        }
        if let Value::AxisCommand(AxisCommand::MoveTo { direction: Some(_), .. }) = value {
            return Err(Reason::Axis(AxisRefusal::NotRotary));
        }
        within(&self.info.limits, &value)?;
        let value = match (&self.axis, &self.conversion, value) {
            (Some(axis), _, Value::AxisCommand(command)) => {
                if let AxisCommand::MoveBy { .. } = command {
                    let position = axis.move_end(command).ok_or(Reason::OutOfRange)?;
                    let to_its_end = AxisCommand::MoveTo { position, direction: None };
                    within(&self.info.limits, &Value::AxisCommand(to_its_end))?;
                }
                Value::AxisCommand(axis.scale.command(command)?)
            }
            (_, Some(conversion), value) => conversion.to_device(value)?,
            (_, None, value) => value,
        };
        within(&self.device_limits, &value)?;
        Ok(value)
    }

    /// A device's target as after a start, for a device whose driver begins anew. What the cycle
    /// keeps itself stays as it is.
    pub fn begin_anew(&mut self) {
        // Every field is named, so that whoever adds one decides here what becomes of it.
        let Target {
            reading,
            axis,
            starts_with,
            owner,
            info: _,
            reported: _,
            conversion: _,
            device_limits: _,
            stated: _,
            converted: _,
        } = self;
        if !matches!(owner, Owner::Device { .. }) {
            return;
        }
        *reading = Reading { value: *starts_with, fresh_at: None };
        if let Some(axis) = axis {
            axis.begin_anew();
        }
    }
}

/// What the server keeps about an axis beyond what it keeps about every target.
pub(crate) struct AxisRecord {
    /// What its machine states with [`Config::configure`](crate::Config::configure).
    pub setup: Option<AxisSetup>,
    pub scale: AxisScale,
    /// The first of the targets that are its parts: [`READ_PARTS`], and behind them
    /// [`MOVE_SETTINGS`].
    pub parts: TargetId,
    /// What its driver reported last, whole and in the drive's values, with where the last move
    /// it took ends as its [`AxisReading::target`].
    reading: AxisReading,
    /// It was given a stop and still moves.
    braking: Option<Braking>,
}

impl AxisRecord {
    /// An axis whose parts are the targets from `parts` on. Without a scale of its machine it is
    /// in its drive's units.
    pub fn new(parts: TargetId) -> AxisRecord {
        AxisRecord {
            setup: None,
            scale: AxisScale::in_the_drives_units(),
            parts,
            reading: AxisReading::INITIAL,
            braking: None,
        }
    }

    fn begin_anew(&mut self) {
        // As in [`Target::begin_anew`].
        let AxisRecord { reading, braking, setup: _, scale: _, parts: _ } = self;
        *reading = AxisReading::INITIAL;
        *braking = None;
    }

    /// The targets that hold the speed and the acceleration of its moves, in the order of
    /// [`MOVE_SETTINGS`].
    pub fn move_settings(&self) -> [TargetId; 2] {
        let first = self.parts + READ_PARTS.len() as TargetId;
        [first, first + 1]
    }

    /// Its whole reading as function blocks see it: in the axis's unit, each amount with its
    /// decimals.
    pub fn shown(&self) -> AxisReading<f64> {
        self.scale.reading(self.reading)
    }

    /// Takes what its driver reports. The driver does not know where the last move ends.
    pub fn report(&mut self, reading: AxisReading) {
        self.reading = AxisReading { target: self.reading.target, ..reading };
    }

    /// Whether it moves or homes, by what its driver reported last.
    pub fn in_motion(&self) -> bool {
        matches!(self.reading.state, AxisState::Moving | AxisState::Homing)
    }

    /// Forgets where its last move ends once it is neither moving nor standing ready: homing,
    /// switched off or in a fault, it is no longer on its way there.
    pub fn drop_abandoned_end(&mut self) {
        if !matches!(self.reading.state, AxisState::Idle | AxisState::Moving) {
            self.drop_move_end();
        }
    }

    /// Forgets where its last move ends.
    pub fn drop_move_end(&mut self) {
        self.reading.target = None;
    }

    /// Where a command would have its move end, in the axis's unit: the position of a
    /// move to one, and for a move by a distance that far from where the axis's last move
    /// ends, or from where the axis stands where it has no such end, which is where the port
    /// says such a move starts whichever drive makes it. `None` for a command that is no such
    /// move, and for an end that is no finite number.
    pub fn move_end(&self, command: AxisCommand) -> Option<f64> {
        let end = match command {
            AxisCommand::MoveTo { position, .. } => position,
            AxisCommand::MoveBy { distance } => self.shown().move_by_starts_at() + distance,
            _ => return None,
        };
        Some(end).filter(|end| end.is_finite())
    }

    /// Where a move by a distance starts now, in the drive's values.
    pub fn move_by_starts_at(&self) -> i32 {
        self.reading.move_by_starts_at()
    }

    /// Notes a command its driver took, with where a move by a distance started as it was given.
    pub fn took(&mut self, command: DriveCommand, by_starts_at: i32) {
        // It switches an axis on that is off. One that is on goes on with what it does.
        if command == AxisCommand::Enable {
            return;
        }
        self.reading.target = match command {
            AxisCommand::MoveTo { position, .. } => Some(position),
            AxisCommand::MoveBy { distance } => by_starts_at.checked_add(distance),
            // A held move still ends where it was going.
            AxisCommand::Hold | AxisCommand::Resume => self.reading.target,
            _ => None,
        };
        self.braking = match command {
            AxisCommand::Stop => Some(self.braking.unwrap_or(Braking::BEGUN)),
            _ => None,
        };
    }

    fn is_to_be_switched_off(&self) -> bool {
        self.braking.is_some_and(|braking| braking.then_off)
    }

    /// It is given a stop and is then to be switched off.
    pub fn stop_then_switch_off(&mut self) {
        let braking = self.braking.unwrap_or(Braking::BEGUN);
        self.braking = Some(Braking { then_off: true, ..braking });
    }

    /// What reaches its driver of a command, by what its machine states for a `Disable` in
    /// motion ([`DisableWhileMoving`]): the command itself, the stop that goes ahead of a
    /// disable, or `None` for a command that changes nothing because the axis is already on its
    /// way to being switched off. `slows_down_within` is in periods.
    pub fn takes(&mut self, command: AxisCommand, slows_down_within: u32) -> Result<Option<AxisCommand>, Reason> {
        if self.is_to_be_switched_off() {
            return match command {
                AxisCommand::Stop => Ok(Some(command)),
                AxisCommand::Disable => Ok(None),
                _ => Err(Reason::Axis(AxisRefusal::Busy)),
            };
        }
        if command != AxisCommand::Disable || !self.in_motion() {
            return Ok(Some(command));
        }
        let stop_not_taken = self.braking.is_some_and(|braking| braking.no_slower_for >= slows_down_within);
        match self.setup.as_ref().map(|setup| setup.disable_while_moving).unwrap_or_default() {
            DisableWhileMoving::Refuse if !stop_not_taken => Err(Reason::Axis(AxisRefusal::Busy)),
            DisableWhileMoving::StopFirst => {
                self.stop_then_switch_off();
                Ok(Some(AxisCommand::Stop))
            }
            DisableWhileMoving::Refuse | DisableWhileMoving::AtOnce => Ok(Some(command)),
        }
    }

    /// Follows it for a period after it was given a stop. Whether it is to be switched off now:
    /// it no longer moves, or has not slowed down for `slows_down_within` periods.
    pub fn brakes(&mut self, slows_down_within: u32) -> bool {
        let Some(braking) = self.braking else {
            return false;
        };
        let moves = self.in_motion();
        let braking = braking.after(self.reading.speed);
        self.braking = Some(braking).filter(|braking| moves || braking.then_off);
        braking.then_off && (!moves || braking.no_slower_for >= slows_down_within)
    }
}

/// How an axis that was given a stop slows down.
#[derive(Clone, Copy)]
struct Braking {
    /// The lowest speed it had since the stop, either way round, in the device's values.
    slowest: u32,
    /// For how many periods it has not been slower.
    no_slower_for: u32,
    /// It is switched off once it no longer moves, or no longer slows down.
    then_off: bool,
}

impl Braking {
    /// As the stop is given.
    const BEGUN: Braking = Braking { slowest: u32::MAX, no_slower_for: 0, then_off: false };

    /// The same after a period in which the axis had this `speed`.
    fn after(self, speed: i32) -> Braking {
        match speed.unsigned_abs() {
            slower if slower < self.slowest => Braking { slowest: slower, no_slower_for: 0, ..self },
            _ => Braking { no_slower_for: self.no_slower_for.saturating_add(1), ..self },
        }
    }
}

/// The unit of an axis's part.
pub(crate) enum PartUnit {
    None,
    /// The axis's, with this behind it.
    OfTheAxis(&'static str),
    Fixed(&'static str),
}

const PER_SECOND: PartUnit = PartUnit::OfTheAxis("/s");

impl PartUnit {
    pub fn on(&self, axis: &TargetInfo) -> Option<String> {
        match self {
            PartUnit::None => None,
            PartUnit::OfTheAxis(behind) => axis.unit.as_ref().map(|unit| format!("{unit}{behind}")),
            PartUnit::Fixed(unit) => Some((*unit).to_owned()),
        }
    }
}

/// A part an axis's reading is published as beside the axis's own state
/// ([`ethercat_port::axis_part`]). The cycle makes it, so an axis has it whatever its driver.
pub(crate) struct ReadPart {
    pub name: &'static str,
    pub unit: PartUnit,
    /// `None` where the drive does not tell it.
    value: fn(&AxisReading<f64>) -> Option<Value>,
}

/// In the order of their targets.
pub(crate) const READ_PARTS: [ReadPart; 8] = [
    ReadPart {
        name: axis_part::POSITION,
        unit: PartUnit::OfTheAxis(""),
        value: |axis| Some(Value::Float(Some(axis.position))),
    },
    ReadPart { name: axis_part::SPEED, unit: PER_SECOND, value: |axis| Some(Value::Float(Some(axis.speed))) },
    ReadPart {
        name: axis_part::TORQUE,
        unit: PartUnit::Fixed(TORQUE_UNIT),
        value: |axis| Some(Value::Float(axis.torque)),
    },
    ReadPart {
        name: axis_part::MOVE_END,
        unit: PartUnit::OfTheAxis(""),
        value: |axis| Some(Value::Float(axis.target)),
    },
    ReadPart { name: axis_part::HELD, unit: PartUnit::None, value: |axis| Some(Value::Boolean(axis.held)) },
    ReadPart {
        name: axis_part::FAULT_CODE,
        unit: PartUnit::None,
        value: |axis| Some(Value::Integer(axis.fault_code.map_or(0, i64::from))),
    },
    ReadPart {
        name: axis_part::SAFE_TORQUE_OFF,
        unit: PartUnit::None,
        value: |axis| axis.safe_torque_off.map(Value::Boolean),
    },
    ReadPart { name: axis_part::REFERENCED, unit: PartUnit::None, value: |axis| Some(Value::Boolean(axis.referenced)) },
];

impl ReadPart {
    /// What it reads of an axis that reads `axis`, as fresh as that reading. A measured amount is
    /// absent until an exchange carried one. What the drive does not tell is never fresh:
    /// unknown, not off.
    pub fn reading(&self, axis: &AxisReading<f64>, fresh_at: Option<u64>) -> Reading {
        match (self.value)(axis) {
            Some(Value::Float(_)) if fresh_at.is_none() => Reading { value: Value::Float(None), fresh_at },
            Some(value) => Reading { value, fresh_at },
            None => Reading { value: Value::Boolean(false), fresh_at: None },
        }
    }
}

/// A part of an axis that holds what its moves are made with ([`ethercat_port::axis_part`]). The
/// cycle keeps it, so an axis has it whatever its driver.
pub(crate) struct MoveSetting {
    pub name: &'static str,
    pub unit: PartUnit,
    /// The axis's limits of this hold for it.
    pub quantity: Quantity,
}

/// In the order of their targets.
pub(crate) const MOVE_SETTINGS: [MoveSetting; 2] = [
    MoveSetting { name: axis_part::MOVE_SPEED, unit: PER_SECOND, quantity: Quantity::Speed },
    MoveSetting {
        name: axis_part::MOVE_ACCELERATION,
        unit: PartUnit::OfTheAxis("/s²"),
        quantity: Quantity::Acceleration,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scale;
    use std::num::NonZeroI32;

    /// A device's count that is written.
    fn valve() -> Target {
        let info = TargetInfo { writable: true, ..TargetInfo::new("Valve", TargetKind::Integer) };
        Target::new(info, Value::Integer(0), Owner::Device { slot: 0, local: 0 })
    }

    #[test]
    fn a_value_that_rounds_to_beyond_its_drivers_limits_is_out_of_range() {
        let mut valve = valve();
        let scale = Scale::new(NonZeroI32::new(10).unwrap(), "bar");
        valve.convert(AttachedConversion::OfANumber(Box::new(scale)));
        valve.device_limits = vec![(Quantity::Value, Limits::between(0, 40))];
        assert_eq!(valve.to_device(Value::Float(Some(4.04))), Ok(Value::Integer(40)));
        assert_eq!(valve.to_device(Value::Float(Some(4.06))), Err(Reason::OutOfRange));
    }

    #[test]
    fn an_integer_is_held_to_limits_exactly_also_where_a_float_no_longer_tells_it_from_the_next() {
        let up_to = |max: f64| [(Quantity::Value, Limits { min: None, max: Some(max) })];
        let from = |min: f64| [(Quantity::Value, Limits { min: Some(min), max: None })];
        // The highest `f64` below 2^63, 1023 below the highest `i64`.
        let highest = 9_223_372_036_854_774_784.0;
        assert_eq!(within(&up_to(highest), &Value::Integer(i64::MAX)), Err(Reason::OutOfRange));
        assert_eq!(within(&up_to(highest), &Value::Integer(i64::MAX - 1022)), Err(Reason::OutOfRange));
        assert_eq!(within(&up_to(highest), &Value::Integer(i64::MAX - 1023)), Ok(()));
        assert_eq!(within(&from(highest), &Value::Integer(i64::MAX - 1023)), Ok(()));
        assert_eq!(within(&from(highest), &Value::Integer(i64::MAX - 1024)), Err(Reason::OutOfRange));
        assert_eq!(within(&up_to(1e300), &Value::Integer(i64::MAX)), Ok(()));
        assert_eq!(within(&from(1e300), &Value::Integer(i64::MAX)), Err(Reason::OutOfRange));
        assert_eq!(within(&from(-1e300), &Value::Integer(i64::MIN)), Ok(()));
    }

    #[test]
    fn an_integer_is_held_to_limits_with_decimals() {
        let limits = [(Quantity::Value, Limits { min: Some(-1.5), max: Some(2.5) })];
        for (number, held) in [(-2, false), (-1, true), (2, true), (3, false)] {
            assert_eq!(within(&limits, &Value::Integer(number)).is_ok(), held, "{number}");
        }
    }

    #[test]
    fn a_fault_codes_part_reads_every_code_as_it_is() {
        let part = READ_PARTS.iter().find(|part| part.name == axis_part::FAULT_CODE).unwrap();
        for code in [1, i32::MAX as u32, 1 << 31, u32::MAX] {
            let axis = AxisReading { fault_code: Some(code), ..AxisRecord::new(0).shown() };
            assert_eq!(part.reading(&axis, Some(1)).value, Value::Integer(code.into()));
        }
    }
}
