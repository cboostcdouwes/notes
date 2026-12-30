use std::time::{Duration, Instant};

/// Index into [`Description::targets`].
pub type TargetId = u16;
/// Index into [`Description::functions`].
pub type FunctionId = u16;
/// Chosen by the sender, echoed in the command's outcome.
pub type CommandId = u64;

/// Fixed for the life of the process.
#[derive(Debug, Clone)]
pub struct Description {
    pub machine: String,
    /// Simulated devices answer in place of a ring: nothing moves.
    pub simulated: bool,
    /// New on every start, so a client can tell that every virtual signal is back at its initial
    /// value and every pending outcome is gone.
    pub boot_id: u64,
    /// Hash of the interface (target names, kinds and units), not of calibration values.
    pub fingerprint: u64,
    pub period: Duration,
    pub targets: Vec<TargetInfo>,
    /// Every device found on the ring, by ring position, whether the configuration declares it
    /// or not.
    pub devices: Vec<Identity>,
    /// The function blocks running in the realtime part, in the order they were added.
    pub functions: Vec<FunctionInfo>,
    /// Every difference between the ring and the configuration. Not empty means the bus stays in
    /// PRE-OP and every command is rejected.
    pub ring_mismatches: Vec<String>,
}

impl Description {
    pub fn target(&self, name: &str) -> Option<TargetId> {
        let index = self.targets.iter().position(|target| target.name == name)?;
        Some(index as TargetId)
    }

    /// The function block `target` is a signal of: one named `<block>.<signal>` that is no
    /// part of a target.
    pub fn function_block_of(&self, target: &TargetInfo) -> Option<&FunctionInfo> {
        let signal_of = |block: &&FunctionInfo| {
            let signal = target.name.strip_prefix(block.name.as_str());
            signal.is_some_and(|signal| signal.starts_with('.'))
        };
        self.functions.iter().find(signal_of).filter(|_| target.part_of.is_none())
    }
}

/// What a device on the ring says it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub vendor: u32,
    pub product: u32,
    pub revision: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetInfo {
    pub name: String,
    pub kind: TargetKind,
    /// Whether a client writes it. A function block sets a virtual signal of its own either way.
    pub writable: bool,
    pub origin: Origin,
    /// Ring position of the device that declared it; `None` for a virtual signal of the
    /// configuration and for the cycle's own. A condition a function block reports of a
    /// device's target has that target's device.
    pub device: Option<u16>,
    /// What an axis can be used for beyond what every axis takes; a command of another feature
    /// is rejected. Empty for a target of another kind.
    pub features: Vec<AxisFeature>,
    /// The limits of the target's quantities. A quantity that is not listed has none, as the
    /// position of a rotary axis. An axis's are those of what it is commanded.
    pub limits: Vec<(Quantity, Limits)>,
    /// The unit of the target's values where its kind doesn't fix one: of an axis the unit of
    /// the positions it is commanded, of a number its own.
    pub unit: Option<String>,
    /// What the codes the target reports mean, by code: of an axis's
    /// [`axis_part::FAULT_CODE`], its drive's fault codes. Empty where there is no such table.
    pub fault_codes: &'static [(u32, &'static str)],
    /// The target this one belongs to, which its name starts with: an axis for its parts and
    /// its conditions, a sensor's first signal for the sensor's other signals. A target an
    /// abstraction of the front end is made of belongs to the abstraction and keeps its name.
    pub part_of: Option<TargetId>,
    /// It is a measurement, which moves in any period: it is read from the state, and only its
    /// coming and going is an event.
    pub measured: bool,
}

impl TargetInfo {
    /// A read-only target of the server's own state, with nothing else stated of it.
    pub fn new(name: impl Into<String>, kind: TargetKind) -> TargetInfo {
        TargetInfo {
            name: name.into(),
            kind,
            writable: false,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
            part_of: None,
            measured: false,
        }
    }

    /// What a fault code of the target means; `None` for a code its driver doesn't know.
    pub fn fault(&self, code: u32) -> Option<&'static str> {
        let found = self.fault_codes.iter().find(|(of, _)| *of == code);
        found.map(|(_, text)| *text)
    }

    /// Of a device's condition [`device_condition::NOT_ANSWERING`] the device, as
    /// `<model>@<position>`; `None` for any other target.
    pub fn not_answering_device(&self) -> Option<&str> {
        let device = self.name.strip_suffix(device_condition::NOT_ANSWERING)?.strip_suffix('.')?;
        // The machine can give a signal of a device such a name, and that one is wired.
        let stated_of_a_device = self.device.is_some() && self.origin == Origin::Virtual;
        Some(device).filter(|_| self.part_of.is_none() && stated_of_a_device)
    }

    pub fn limits_of(&self, quantity: Quantity) -> Option<Limits> {
        let found = self.limits.iter().find(|(of, _)| *of == quantity);
        found.map(|(_, limits)| *limits)
    }
}

/// What of a target's value a limit bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::VariantArray)]
#[non_exhaustive]
pub enum Quantity {
    /// The value itself, where a target has one number: an analog output's counts, the range
    /// an axis's position part reads within.
    Value,
    /// An axis's position, in the target's unit.
    Position,
    /// An axis's speed, in the target's unit per second.
    Speed,
    /// An axis's acceleration, in the target's unit per second squared.
    Acceleration,
    /// An axis's torque, in percent of rated torque.
    Torque,
}

/// The bounds of one quantity, both included, in the target's unit, with decimals where that
/// unit has them. A side that is `None` is not bounded.
///
/// On a target that takes commands they bound what is commanded: the cycle rejects a value
/// outside them as [`Reason::OutOfRange`] before it reaches the device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Limits {
    /// No bound on either side. Stating it says that a quantity has no limits, as the position
    /// of a rotary axis.
    pub const UNBOUNDED: Limits = Limits {
        min: None,
        max: None,
    };

    pub fn between(min: impl Into<f64>, max: impl Into<f64>) -> Limits {
        Limits {
            min: Some(min.into()),
            max: Some(max.into()),
        }
    }

    /// Whether an amount is within them. The amount is compared as it is, decimals included:
    /// 100.4 is above a highest of 100. An amount that is no number is within none.
    pub fn contains(&self, amount: f64) -> bool {
        let above_the_lowest = self.min.is_none_or(|min| amount >= min);
        let below_the_highest = self.max.is_none_or(|max| amount <= max);
        !amount.is_nan() && above_the_lowest && below_the_highest
    }

    /// The limits that hold what both hold.
    pub fn within(self, other: Limits) -> Limits {
        let narrower = |a: Option<f64>, b: Option<f64>, pick: fn(f64, f64) -> f64| match (a, b) {
            (Some(a), Some(b)) => Some(pick(a, b)),
            (one, other) => one.or(other),
        };
        Limits {
            min: narrower(self.min, other.min, f64::max),
            max: narrower(self.max, other.max, f64::min),
        }
    }

    /// Whether no value is within them.
    pub fn is_empty(&self) -> bool {
        matches!((self.min, self.max), (Some(min), Some(max)) if min > max)
    }
}

/// Where a target's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// An exchange with a device carries it: an input is not known until one did, and stale
    /// after one failed.
    Wired,
    /// The server's own state, which no terminal backs: always known, never stale.
    Virtual,
}

/// The type of a target's value. Whether a client writes it is
/// [`TargetInfo::writable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::VariantArray)]
#[non_exhaustive]
pub enum TargetKind {
    /// A level.
    Digital,
    /// A number in the target's unit: a measured quantity, a count, a code, an output's setting.
    /// A target that takes whole numbers only, as an analog terminal's counts, refuses one with
    /// decimals as [`Reason::WrongValueKind`].
    Number,
    /// A positioning axis: takes [`Value::AxisCommand`] and reads as its state
    /// ([`Value::Axis`]). What else it reports are its parts ([`axis_part`]) and its conditions
    /// ([`axis_condition`]), each a target of its own.
    Axis,
    /// One function block of a safety controller's logic.
    SafetyBlock,
}

impl TargetKind {
    /// The kind of the target that holds this value, or takes it as a command.
    pub fn of(value: &Value) -> TargetKind {
        match value {
            Value::Digital(_) => TargetKind::Digital,
            Value::Number(_) => TargetKind::Number,
            Value::Axis(_) | Value::AxisCommand(_) => TargetKind::Axis,
            Value::SafetyBlock(_) => TargetKind::SafetyBlock,
        }
    }

    /// Whether a command with this value can be meant for a target of this kind.
    pub fn takes(self, value: &Value) -> bool {
        // An axis takes commands, not a state, and nobody writes that a value is absent.
        let a_reading_only = matches!(value, Value::Axis(_) | Value::Number(None));
        TargetKind::of(value) == self && !a_reading_only
    }

    pub fn name(self) -> &'static str {
        match self {
            TargetKind::Digital => "digital",
            TargetKind::Number => "number",
            TargetKind::Axis => "axis",
            TargetKind::SafetyBlock => "safety_block",
        }
    }
}

/// A function block: the functions the configuration added under one name.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionInfo {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, strum::EnumCount)]
#[non_exhaustive]
pub enum Value {
    Digital(bool),
    /// The state of an axis.
    Axis(AxisState),
    /// What an axis is told to do. Never a reading.
    AxisCommand(AxisCommand),
    /// In the target's unit, always a finite number. `None` while the sensor exchanges but
    /// has no measurement; what is written is never absent. A whole number of 32 bits, signed
    /// or not, is held exactly.
    Number(Option<f64>),
    SafetyBlock(BlockStatus),
}

/// A safety function block as the safety logic reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockStatus {
    /// The block's state as the safety logic numbers it. [`BlockState::of`] names it; a state
    /// only the block's own type has is a number without a name.
    pub state: u8,
    /// The block's diagnosis word.
    pub diag: u16,
}

/// The states of a safety function block that have a name, each with the number the safety
/// logic gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::VariantArray)]
#[non_exhaustive]
#[repr(u8)]
pub enum BlockState {
    /// The safety logic gave no data.
    Undefined = 0,
    Run = 1,
    Stop = 2,
    Safe = 3,
    Error = 4,
    Reset = 5,
    Start = 6,
}

impl BlockState {
    /// The state the safety logic gives this number, where it has a name.
    pub fn of(number: u8) -> Option<BlockState> {
        Self::ALL.iter().copied().find(|state| state.number() == number)
    }

    pub const fn number(self) -> u8 {
        self as u8
    }
}

impl Value {
    pub const fn whole(number: i32) -> Value {
        Value::Number(Some(number as f64))
    }

    /// Whether going from `before` to this value is reported as an [`Event::Changed`]: any
    /// change is, and of a measurement ([`TargetInfo::measured`]) only that it starts or stops
    /// being there.
    pub fn changed(&self, before: &Value, measured: bool) -> bool {
        match (self, before) {
            (Value::Number(now), Value::Number(before)) if measured => {
                now.is_some() != before.is_some()
            }
            _ => self != before,
        }
    }

    /// Calls `each` for every quantity this value writes, with the amount as it is written:
    /// a number, the position of an axis's move, and the speed or torque an axis is to follow.
    /// A move by a distance commands no position by itself: where it ends depends on where the
    /// axis is. A speed the axis is to follow counts by its size, either way round.
    pub fn quantities(&self, mut each: impl FnMut(Quantity, f64)) {
        match *self {
            Value::AxisCommand(AxisCommand::MoveTo { position, .. }) => {
                each(Quantity::Position, position);
            }
            // Standing still is within any limits of a speed.
            Value::AxisCommand(AxisCommand::Speed { speed }) if speed != 0.0 => {
                each(Quantity::Speed, speed.abs());
            }
            Value::AxisCommand(AxisCommand::Torque { torque }) => {
                each(Quantity::Torque, torque);
            }
            Value::Number(Some(number)) => each(Quantity::Value, number),
            _ => {}
        }
    }

    /// Whether every amount this value carries is a finite number. A value that is not one is
    /// no command: the cycle rejects it whoever gives it.
    pub fn is_finite(&self) -> bool {
        match *self {
            Value::Number(Some(number)) => number.is_finite(),
            Value::AxisCommand(command) => command.amount().is_none_or(f64::is_finite),
            _ => true,
        }
    }

    pub fn digital(self) -> Result<bool, Reason> {
        match self {
            Value::Digital(level) => Ok(level),
            _ => Err(Reason::WrongValueKind),
        }
    }

    pub fn number(self) -> Result<f64, Reason> {
        match self {
            Value::Number(Some(number)) => Ok(number),
            _ => Err(Reason::WrongValueKind),
        }
    }

    /// A number as the whole number it is: one with decimals is refused, never rounded.
    pub fn counts(self) -> Result<i32, Reason> {
        let number = self.number()?;
        let counts = number as i32;
        match f64::from(counts) == number {
            true => Ok(counts),
            false if number.trunc() == number => Err(Reason::OutOfRange),
            false => Err(Reason::WrongValueKind),
        }
    }

    pub fn axis_command(self) -> Result<AxisCommand, Reason> {
        match self {
            Value::AxisCommand(command) => Ok(command),
            _ => Err(Reason::WrongValueKind),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::VariantArray)]
#[non_exhaustive]
pub enum AxisState {
    /// The power stage is off and stays off until it is enabled.
    Disabled,
    NotHomed,
    Idle,
    Homing,
    Moving,
    Error,
}

/// Which way round a rotary axis goes to a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The shorter way; the positive one where both are as long.
    Shortest,
    Positive,
    Negative,
}

/// What an axis is told to do. `Amount` is what a position, a distance, a speed and a torque
/// in it are: a value with decimals in the target's unit where a client or a function block
/// gives the command, and a whole number of the drive's units where the axis's driver gets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumCount)]
pub enum AxisCommand<Amount = f64> {
    /// Switch the power stage on. It is off from the start, and after a `Disable`, a fault or a
    /// loss of power, until this. While it is off the axis reads as disabled and takes nothing
    /// that would move it.
    Enable,
    /// Switch the power stage off.
    Disable,
    Home,
    /// A move to a position in the target's unit, at the speed and the acceleration the axis's
    /// two settings hold ([`axis_part`]). Given while a move is under way it replaces that
    /// move: the axis goes on to this position, at the settings as they are now, without
    /// stopping. A replacement given before the drive has taken the move before it is refused
    /// as busy.
    /// `direction` is for a rotary axis: which way round it goes there, the shorter way where
    /// none is given. On any other axis a direction is refused.
    MoveTo {
        position: Amount,
        direction: Option<Direction>,
    },
    /// A move by a distance in the target's unit, from where the axis's last move ends
    /// ([`axis_part::MOVE_END`]), or from its position where it has no such end. Made as
    /// `MoveTo` is, and held to the same positions. Only an axis whose drive moves by a
    /// distance itself takes it ([`AxisFeature::RelativePositioning`]): nothing works out a
    /// position for a drive that does not, so a client of such an axis gives a `MoveTo`.
    MoveBy { distance: Amount },
    /// Go at a speed, in the target's unit per second, its sign the direction, until another
    /// command. Made to be given anew in any period: the axis follows the last one given, and
    /// only a `Stop` ends it. Zero stands still without ending it.
    Speed { speed: Amount },
    /// Push with a torque, in percent of rated torque, its sign the direction, until another
    /// command. Given and ended as `Speed`. The drive takes it as fine as it resolves a torque.
    Torque { torque: Amount },
    Stop,
    /// Brake to a standstill and keep the `MoveTo` or `MoveBy` under way for a `Resume`. A
    /// `Stop` drops it. Only an axis with [`AxisFeature::Hold`] takes this and `Resume`.
    Hold,
    /// Go on with the held move, to the target it had, at the speed and the acceleration it had.
    Resume,
    ResetFault,
}

/// What an axis can be used for beyond what every axis takes: an enable, a disable, a home, a
/// stop and a fault reset.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::VariantArray)]
#[cfg_attr(feature = "machine-file", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "machine-file", serde(rename_all = "snake_case"))]
#[non_exhaustive]
pub enum AxisFeature {
    /// A move to a position.
    Positioning,
    /// Following a speed.
    Speed,
    /// Following a torque.
    Torque,
    /// A move by a distance, which the drive makes itself.
    RelativePositioning,
    /// The hold and the resume of a move.
    Hold,
}

impl<Amount> AxisCommand<Amount> {
    /// The amount in the command: the position of a move to one, the distance of a move by
    /// one, the speed or the torque to follow. `None` for a command without one.
    pub fn amount(&self) -> Option<Amount>
    where
        Amount: Copy,
    {
        match *self {
            AxisCommand::MoveTo { position: amount, .. }
            | AxisCommand::MoveBy { distance: amount }
            | AxisCommand::Speed { speed: amount }
            | AxisCommand::Torque { torque: amount } => Some(amount),
            _ => None,
        }
    }

    /// The same command with its amount as `amount` makes it: for the crossing between the
    /// target's unit and the drive's.
    pub fn try_map<To, Refused>(
        self,
        mut amount: impl FnMut(Amount) -> Result<To, Refused>,
    ) -> Result<AxisCommand<To>, Refused> {
        Ok(match self {
            AxisCommand::Enable => AxisCommand::Enable,
            AxisCommand::Disable => AxisCommand::Disable,
            AxisCommand::Home => AxisCommand::Home,
            AxisCommand::MoveTo { position, direction } => AxisCommand::MoveTo {
                position: amount(position)?,
                direction,
            },
            AxisCommand::MoveBy { distance } => AxisCommand::MoveBy { distance: amount(distance)? },
            AxisCommand::Speed { speed } => AxisCommand::Speed { speed: amount(speed)? },
            AxisCommand::Torque { torque } => AxisCommand::Torque { torque: amount(torque)? },
            AxisCommand::Stop => AxisCommand::Stop,
            AxisCommand::Hold => AxisCommand::Hold,
            AxisCommand::Resume => AxisCommand::Resume,
            AxisCommand::ResetFault => AxisCommand::ResetFault,
        })
    }

    /// The feature an axis needs for this command, or `None` where every axis takes it.
    pub fn feature(&self) -> Option<AxisFeature> {
        match self {
            AxisCommand::Enable
            | AxisCommand::Disable
            | AxisCommand::Home
            | AxisCommand::Stop
            | AxisCommand::ResetFault => None,
            AxisCommand::Hold | AxisCommand::Resume => Some(AxisFeature::Hold),
            AxisCommand::MoveTo { .. } => Some(AxisFeature::Positioning),
            AxisCommand::MoveBy { .. } => Some(AxisFeature::RelativePositioning),
            AxisCommand::Speed { .. } => Some(AxisFeature::Speed),
            AxisCommand::Torque { .. } => Some(AxisFeature::Torque),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Command {
    pub id: CommandId,
    pub target: TargetId,
    pub value: Value,
}

/// The latest period, as the cycle thread published it.
#[derive(Debug, Clone)]
pub struct State {
    /// Counts periods since start.
    pub period: u64,
    /// Monotonic time at the start of this period.
    pub at: Instant,
    /// The last time control of the machine was lost ([`bus_target::IN_CONTROL`]). `None` before
    /// the first: the time from the start to the first whole exchange is none.
    pub control_loss: Option<ControlLoss>,
    /// One per target, in [`Description::targets`] order.
    pub readings: Box<[Reading]>,
}

/// A time in which the machine was held in its start state.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlLoss {
    /// How many there were since the start, with this one.
    pub count: u64,
    pub cause: NotReached,
    /// From the last whole exchange before it to the period that is in control again, and until
    /// then to this period.
    pub lasted: Duration,
    /// The machine is in control again.
    pub over: bool,
}

/// What keeps commands from the devices, and with them the machine from the server's control.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumCount, thiserror::Error)]
pub enum NotReached {
    /// [`Description::ring_mismatches`] has the differences.
    #[error("the ring does not match the machine's configuration")]
    RingMismatch,
    /// No exchange was whole since the start.
    #[error("the server has not reached every device since it started")]
    NoExchangeYet,
    /// No frame came back from the ring.
    #[error("the ring does not answer")]
    NoFrame,
    /// Frames came back, but not every device took part in them.
    #[error("a device on the ring does not take part")]
    DevicesMissing,
    /// The exchanges were whole, but the server itself was late for one for too long.
    #[error("the server was held up: give commands again")]
    ServerLate,
    #[error("the server is ending")]
    ServerEnds,
    /// This function block asked for the start state. The sentence does not name it.
    #[error("the machine is held in its start state")]
    AskedFor(FunctionId),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// For an input the last decoded level, for an output what the next exchange carries, for a
    /// virtual signal its value.
    pub value: Value,
    /// Period of the last valid exchange that carried it; for a target of [`Origin::Virtual`]
    /// the period of the state. `None` means never: the value is not a reading and must not be
    /// shown as one.
    pub fresh_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Event {
    #[non_exhaustive]
    Outcome {
        id: CommandId,
        outcome: Outcome,
        period: u64,
    },
    /// A target's value changed in this period, as [`Value::changed`] defines a change. One
    /// target can have several in one period; they come in the order they happened.
    #[non_exhaustive]
    Changed {
        target: TargetId,
        value: Value,
        period: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Carried by an exchange the devices acknowledged; for a virtual signal, written.
    Applied,
    /// Did not reach the outputs, or was taken back from them before an exchange was whole
    /// ([`Reason::DevicesNotReached`]).
    Rejected(Reason),
}

/// Why a command was rejected. It displays as a sentence for a person at the machine who has to
/// act on it. The sentence of a rejection by a function block does not name the block, whose
/// name is in [`Description::functions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumCount, thiserror::Error)]
#[non_exhaustive]
pub enum Reason {
    /// This command did not reach its target.
    #[error("an earlier command of the same group was rejected")]
    EarlierOfGroupRejected,
    /// A function called for every command refused it, with the function's own reason.
    #[error("{why}")]
    Refused {
        function: FunctionId,
        why: &'static str,
    },
    /// No command reaches the devices now. Whether that lasted long enough for their outputs
    /// to be at the values they start with, and the axes switched off, is what
    /// [`bus_target::IN_CONTROL`] tells.
    // Provisional name.
    #[error(transparent)]
    DevicesNotReached(NotReached),
    #[error("the machine has no such target")]
    UnknownTarget,
    #[error("the target is read-only")]
    ReadOnly,
    #[error("the target does not take this kind of value")]
    WrongValueKind,
    #[error("the value is outside the target's limits")]
    OutOfRange,
    /// The axis's driver does not take the command, or the machine states the commands the axis
    /// is used with and this is not one of them.
    #[error("the axis does not have this command")]
    NoSuchCommand,
    /// The axis has the command and does not take it now.
    #[error(transparent)]
    Axis(#[from] AxisRefusal),
    /// The device's own reason.
    #[error("the device refused it: {0}")]
    Device(&'static str),
}

/// Why an axis does not take a command now. The same on every drive: a driver gives a reason
/// of its own ([`Reason::Device`]) only for what no other drive has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::VariantArray, thiserror::Error)]
#[non_exhaustive]
pub enum AxisRefusal {
    /// The power stage is off or still coming on.
    #[error("the power stage is off: enable the axis first")]
    NotEnabled,
    #[error("the axis has no reference: home it first")]
    NotHomed,
    /// The drive is in a fault, or a move that failed left the axis in error.
    #[error("the axis is in a fault, or gave up a command")]
    Faulted,
    #[error("the drive reports no fault to reset")]
    NotFaulted,
    /// Something is queued, running or held.
    #[error("the axis is busy with an earlier command")]
    Busy,
    /// No move is queued either.
    #[error("no move is under way to hold")]
    NoMove,
    #[error("no move is held")]
    NotHeld,
    #[error("the safety circuit keeps the torque off: close it and reset it first")]
    SafeTorqueOff,
    /// The axis's [`axis_part::MOVE_SPEED`] holds no speed: the machine states no highest
    /// speed for the axis, and nothing was written to the setting.
    #[error("the axis has no speed for its moves: write its move speed")]
    SpeedNotStated,
    /// The axis's [`axis_part::MOVE_ACCELERATION`] holds none, likewise.
    #[error("the axis has no acceleration for its moves: write its move acceleration")]
    AccelerationNotStated,
    /// A move names a direction and the axis is not rotary.
    // Provisional name.
    #[error("a direction is only for a rotary axis")]
    NotRotary,
    /// Nothing that moves the axis is taken.
    #[error("the driver could not verify the drive's setup at the start")]
    SetupUnverified,
}

/// Every value of each list a front end passes on, for a test that has to see them all: one
/// that checks that no value is left without a counterpart in an interface. The compiler
/// keeps each complete: a list of plain values is derived from its enum, and a list of
/// examples has as many places as its enum has kinds of value.
macro_rules! every_value {
    ($($of:ident),*) => {$(
        impl $of {
            pub const ALL: &'static [$of] = <$of as strum::VariantArray>::VARIANTS;
        }
    )*};
}
every_value!(Quantity, TargetKind, AxisState, AxisFeature, AxisRefusal, BlockState);

impl Value {
    /// One value of every kind.
    pub const ONE_OF_EACH: [Value; <Value as strum::EnumCount>::COUNT] = [
        Value::Digital(true),
        Value::Axis(AxisState::Idle),
        Value::AxisCommand(AxisCommand::Stop),
        Value::Number(Some(1.5)),
        Value::SafetyBlock(BlockStatus { state: BlockState::Run.number(), diag: 2 }),
    ];
}

impl AxisCommand {
    /// One command of every kind, with amounts that are told apart.
    pub const ONE_OF_EACH: [AxisCommand; <AxisCommand as strum::EnumCount>::COUNT] = [
        AxisCommand::Enable,
        AxisCommand::Disable,
        AxisCommand::Home,
        AxisCommand::MoveTo {
            position: -5.5,
            direction: Some(Direction::Negative),
        },
        AxisCommand::MoveBy { distance: 9.25 },
        AxisCommand::Speed { speed: -8.5 },
        AxisCommand::Torque { torque: 12.5 },
        AxisCommand::Stop,
        AxisCommand::Hold,
        AxisCommand::Resume,
        AxisCommand::ResetFault,
    ];
}

impl Reason {
    /// One reason of every kind.
    pub const ONE_OF_EACH: [Reason; <Reason as strum::EnumCount>::COUNT] = [
        Reason::EarlierOfGroupRejected,
        Reason::Refused {
            function: 1,
            why: "refused",
        },
        Reason::DevicesNotReached(NotReached::NoFrame),
        Reason::UnknownTarget,
        Reason::ReadOnly,
        Reason::WrongValueKind,
        Reason::OutOfRange,
        Reason::NoSuchCommand,
        Reason::Axis(AxisRefusal::Busy),
        Reason::Device("refused by the device"),
    ];
}

impl NotReached {
    /// One cause of every kind.
    pub const ONE_OF_EACH: [NotReached; <NotReached as strum::EnumCount>::COUNT] = [
        NotReached::RingMismatch,
        NotReached::NoExchangeYet,
        NotReached::NoFrame,
        NotReached::DevicesMissing,
        NotReached::ServerLate,
        NotReached::ServerEnds,
        NotReached::AskedFor(1),
    ];
}

/// The parts every axis has beside its conditions, the same on every drive: each the signal
/// named `<axis>.<part>`. The cycle makes them of what the axis's driver reports and keeps the
/// two settings itself, so no driver declares one. A measured part holds none until an
/// exchange has carried the axis's reading.
pub mod axis_part {
    /// Where the axis is, in the axis's unit. A measurement.
    pub const POSITION: &str = "position";
    /// How fast the axis goes, in the axis's unit per second, its sign the direction. A
    /// measurement.
    pub const SPEED: &str = "speed";
    /// The torque the drive reports, in percent of rated torque, with the decimals the drive
    /// reports. A measurement, which holds none where the drive does not report it.
    pub const TORQUE: &str = "torque";
    /// Where the last move the axis took ends, in the axis's unit, while the axis moves there
    /// or stands there. A measurement, which holds none once the axis was stopped, homed,
    /// switched off or in a fault, and before its first move.
    pub const MOVE_END: &str = "move_end";
    /// A hold was asked for: true while the axis brakes for it and while it stands held. A
    /// level, never true on an axis without the feature.
    pub const HELD: &str = "held";
    /// The drive's fault code while it reports a fault and puts the code on the wire, else 0.
    /// A number; the description of this part says what the codes mean.
    pub const FAULT_CODE: &str = "fault_code";
    /// The safety circuit keeps the torque off: a level, true while the drive's safe-torque-off
    /// input is open. It is never fresh where the drive does not tell, which means unknown,
    /// never closed.
    pub const SAFE_TORQUE_OFF: &str = "safe_torque_off";
    /// The axis has its reference: its position counts from where its homing put it. A level,
    /// which also tells it of an axis that is switched off or in a fault, where the axis's state
    /// does not.
    pub const REFERENCED: &str = "referenced";
    /// The speed the axis's moves are made at, in the axis's unit per second: a number a client
    /// or a function block writes, on an axis that takes moves. It starts at the
    /// highest speed the machine states for the axis, or at 0, which is none, where it states
    /// no highest. A write is for the moves given after it; a move under way keeps its speed.
    pub const MOVE_SPEED: &str = "move_speed";
    /// The acceleration and the deceleration the axis's moves are made with, in the axis's
    /// unit per second squared. As [`MOVE_SPEED`] otherwise.
    pub const MOVE_ACCELERATION: &str = "move_acceleration";
}

/// The names of the cycle's own targets, which every machine has: what the ring and the cycle
/// are doing, for a client and for a function block alike.
pub mod bus_target {
    /// The last exchange with the ring failed. A level.
    pub const EXCHANGE_FAILED: &str = "bus.exchange_failed";
    /// How many exchanges failed since the start. A whole number, which stops counting at
    /// `i32::MAX`.
    pub const FAILED_EXCHANGES: &str = "bus.failed_exchanges";
    /// How many periods' deadlines passed before the cycle got to them, since the start. A
    /// number, as `FAILED_EXCHANGES`.
    pub const OVERRUNS: &str = "bus.overruns";
    /// How long the cycle's functions took in the last period, in microseconds. A measurement:
    /// it moves in every period, so it is read from the state and makes no events.
    pub const FUNCTIONS_TIME: &str = "bus.functions_time";
    /// The longest the cycle's functions took in one period within the last second, in
    /// microseconds. A measurement. It shows a slow period for a second and then lets go.
    pub const FUNCTIONS_LONGEST: &str = "bus.functions_longest";
    /// How long the cycle worked in the period before the one read, from its wake-up to the
    /// end of publishing, in microseconds: a period's own end comes after its state is
    /// published. A measurement, as `FUNCTIONS_TIME`.
    pub const CYCLE_TIME: &str = "bus.cycle_time";
    /// The longest the cycle worked in one period within the last second, in microseconds. A
    /// measurement, as `FUNCTIONS_LONGEST`: against the period it tells how much room is left.
    pub const CYCLE_LONGEST: &str = "bus.cycle_longest";
    /// How long after its planned time the last period started, in microseconds: how late the
    /// operating system woke the cycle, or how far the period before ran over. A measurement,
    /// as `FUNCTIONS_TIME`.
    pub const WAKE_LATE_TIME: &str = "bus.wake_late_time";
    /// The longest a period started after its planned time within the last second, in
    /// microseconds. A measurement, as `FUNCTIONS_LONGEST`.
    pub const WAKE_LATE_LONGEST: &str = "bus.wake_late_longest";
    /// How long the last period's exchange with the ring took, in microseconds. A measurement,
    /// as `FUNCTIONS_TIME`. Nothing where the ring is not exchanged with.
    pub const EXCHANGE_TIME: &str = "bus.exchange_time";
    /// The longest an exchange with the ring took within the last second, in microseconds. A
    /// measurement, as `FUNCTIONS_LONGEST`. Nothing where the ring is not exchanged with.
    pub const EXCHANGE_LONGEST: &str = "bus.exchange_longest";
    /// The server controls the machine: the last whole exchange with the ring is recent enough
    /// and no function block asks for the start state. A level. When it goes off, every output
    /// of a device goes to the value it starts with and every axis is stopped and switched off;
    /// while it is off a command to a device is refused, except an axis's stop and disable. It
    /// is off from the start until the period after the first whole exchange.
    // Provisional name.
    pub const IN_CONTROL: &str = "bus.in_control";
    /// Every name above.
    pub const ALL: &[&str] = &[
        EXCHANGE_FAILED,
        FAILED_EXCHANGES,
        OVERRUNS,
        FUNCTIONS_TIME,
        FUNCTIONS_LONGEST,
        CYCLE_TIME,
        CYCLE_LONGEST,
        WAKE_LATE_TIME,
        WAKE_LATE_LONGEST,
        EXCHANGE_TIME,
        EXCHANGE_LONGEST,
        IN_CONTROL,
    ];
}

/// The codes of the conditions an axis can have, the same on every drive: an axis's condition
/// is the signal named `<axis>.<code>`, described as a part of the axis. A driver declares those it can tell, and codes of its
/// own only for what no other drive has.
pub mod axis_condition {
    /// The drive is in a fault.
    pub const DRIVE_FAULT: &str = "drive_fault";
    /// The power stage went off without a `Disable` and without a fault; lasts until the next
    /// `Enable`.
    pub const POWER_LOST: &str = "power_lost";
    /// The last homing run failed; lasts until the next one starts.
    pub const HOMING_FAILED: &str = "homing_failed";
    /// The drive did not take a command in time, so the axis gave it up: a home, a move or a
    /// followed setpoint until the axis is homed, an `Enable` until the next one, a fault reset
    /// until the next one or an `Enable`.
    pub const COMMAND_NOT_TAKEN: &str = "command_not_taken";
}

/// The codes of the conditions every device on the ring has, whatever its model: the signal
/// named `<model>@<position>.<code>`. The cycle states them, not the device's driver.
pub mod device_condition {
    /// Exchanges are incomplete and the device does not answer by the address the set-up of the
    /// ring gave it: it is off the ring, or it lost its supply and with it the address. While no
    /// frame comes back at all it stays as it was.
    // Provisional name.
    pub const NOT_ANSWERING: &str = "not_answering";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_examples_holds_every_kind_of_value_once() {
        fn kinds<T>(of: &[T]) -> usize {
            let mut seen = Vec::new();
            for value in of {
                let kind = std::mem::discriminant(value);
                assert!(!seen.contains(&kind), "a kind is listed twice");
                seen.push(kind);
            }
            seen.len()
        }
        assert_eq!(kinds(&Value::ONE_OF_EACH), <Value as strum::EnumCount>::COUNT);
        assert_eq!(kinds(&AxisCommand::ONE_OF_EACH), <AxisCommand as strum::EnumCount>::COUNT);
        assert_eq!(kinds(&Reason::ONE_OF_EACH), <Reason as strum::EnumCount>::COUNT);
        assert_eq!(kinds(&NotReached::ONE_OF_EACH), <NotReached as strum::EnumCount>::COUNT);
    }

    #[test]
    fn a_reason_that_holds_an_axis_refusal_or_a_cause_reads_as_that_one_does() {
        for refusal in AxisRefusal::ALL {
            assert_eq!(Reason::from(*refusal), Reason::Axis(*refusal));
            assert_eq!(Reason::Axis(*refusal).to_string(), refusal.to_string());
        }
        for cause in NotReached::ONE_OF_EACH {
            assert_eq!(Reason::DevicesNotReached(cause).to_string(), cause.to_string());
        }
    }

    #[test]
    fn every_reason_has_a_sentence_no_other_has() {
        let axis = AxisRefusal::ALL.iter().map(|refusal| Reason::Axis(*refusal));
        let not_reached = NotReached::ONE_OF_EACH.into_iter().map(Reason::DevicesNotReached);
        let mut told = std::collections::HashMap::new();
        for reason in Reason::ONE_OF_EACH.into_iter().chain(axis).chain(not_reached) {
            let other = told.insert(reason.to_string(), reason);
            assert!(other.is_none_or(|other| other == reason), "{reason:?} and {other:?}");
        }
        assert!(!told.contains_key(""));
    }

    #[test]
    fn a_device_does_not_answer_where_the_server_states_it_and_not_where_a_wired_signal_has_that_name() {
        let name = format!("EL2008@3.{}", device_condition::NOT_ANSWERING);
        let of_the_device = TargetInfo { device: Some(3), ..TargetInfo::new(name, TargetKind::Digital) };
        let stated = TargetInfo { origin: Origin::Virtual, ..of_the_device.clone() };
        assert_eq!(stated.not_answering_device(), Some("EL2008@3"));
        let wired = TargetInfo { origin: Origin::Wired, ..of_the_device };
        assert_eq!(wired.not_answering_device(), None);
    }

    #[test]
    fn a_block_state_is_named_by_its_number_and_a_number_without_a_name_by_none() {
        for state in BlockState::ALL {
            assert_eq!(BlockState::of(state.number()), Some(*state));
        }
        let unnamed = (0..=u8::MAX).find(|number| BlockState::ALL.iter().all(|state| state.number() != *number));
        assert_eq!(BlockState::of(unnamed.unwrap()), None);
    }

    #[test]
    fn limits_within_others_hold_what_both_hold_and_an_open_side_takes_the_others_bound() {
        let stated = Limits { min: Some(0.0), max: None };
        let declared = Limits::between(-10, 10);
        assert_eq!(stated.within(declared), Limits::between(0, 10));
        assert_eq!(declared.within(stated), Limits::between(0, 10));
    }

    #[test]
    fn limits_whose_lower_bound_is_above_the_upper_are_empty() {
        assert!(Limits::between(5, 10).within(Limits::between(11, 20)).is_empty());
        assert!(!Limits::between(5, 5).is_empty());
        assert!(!Limits { min: Some(5.0), max: None }.is_empty());
    }

    #[test]
    fn a_side_without_a_bound_takes_every_amount() {
        let at_least = Limits {
            min: Some(10.0),
            max: None,
        };
        assert!(!at_least.contains(9.0));
        assert!(at_least.contains(10.0));
        assert!(at_least.contains(f64::MAX));
    }

    #[test]
    fn both_bounds_are_included() {
        let limits = Limits::between(-5, 5);
        assert!(limits.contains(-5.0) && limits.contains(5.0));
        assert!(!limits.contains(-6.0) && !limits.contains(6.0));
    }

    #[test]
    fn an_amount_is_held_to_limits_with_its_decimals_and_one_that_is_no_number_to_none() {
        assert!(Limits::between(0, 37.5).contains(37.5));
        assert!(!Limits::between(0, 37.5).contains(37.6));
        let limits = Limits::between(0, 100);
        assert!(limits.contains(99.9));
        assert!(!limits.contains(100.4));
        assert!(!limits.contains(-0.1));
        assert!(!limits.contains(f64::NAN));
        assert!(!Limits::UNBOUNDED.contains(f64::NAN));
        assert!(!limits.contains(f64::INFINITY));
    }

    #[test]
    fn every_change_of_a_number_is_reported_and_of_a_measurement_only_its_coming_and_going() {
        let number = |number| Value::Number(Some(number));
        assert!(number(37.5).changed(&number(37.4), false));
        assert!(!number(37.5).changed(&number(37.5), false));
        assert!(!number(37.5).changed(&number(37.4), true));
        assert!(number(37.5).changed(&Value::Number(None), true));
        assert!(Value::Number(None).changed(&number(37.5), true));
    }

    #[test]
    fn every_whole_number_of_32_bits_reads_back_as_itself() {
        for number in [i32::MIN, -1, 0, 1, i32::MAX - 1, i32::MAX] {
            assert_eq!(Value::whole(number).counts(), Ok(number));
        }
    }

    #[test]
    fn a_number_that_is_not_whole_is_no_count_and_a_whole_one_beyond_32_bits_is_out_of_range() {
        for not_whole in [40.5, -0.1, f64::from(i32::MAX) + 0.5, f64::NAN] {
            assert_eq!(Value::Number(Some(not_whole)).counts(), Err(Reason::WrongValueKind), "{not_whole}");
        }
        for beyond in [f64::from(i32::MAX) + 1.0, f64::from(i32::MIN) - 1.0, f64::from(u32::MAX), f64::INFINITY] {
            assert_eq!(Value::Number(Some(beyond)).counts(), Err(Reason::OutOfRange), "{beyond}");
        }
    }

    #[test]
    fn an_absent_number_and_a_value_of_another_kind_are_neither_a_number_nor_a_count() {
        for value in [Value::Number(None), Value::Digital(true)] {
            assert_eq!(value.number(), Err(Reason::WrongValueKind), "{value:?}");
            assert_eq!(value.counts(), Err(Reason::WrongValueKind), "{value:?}");
        }
    }

    #[test]
    fn a_value_that_is_not_a_finite_number_is_told_apart() {
        for no_number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!Value::Number(Some(no_number)).is_finite(), "{no_number}");
        }
        assert!(Value::Number(Some(0.1)).is_finite());
        assert!(Value::whole(3).is_finite() && Value::Digital(true).is_finite());
        let follow = |speed| Value::AxisCommand(AxisCommand::Speed { speed });
        assert!(follow(1.5).is_finite() && !follow(f64::NAN).is_finite());
        assert!(Value::AxisCommand(AxisCommand::Stop).is_finite());
    }

    #[test]
    fn a_command_keeps_what_it_is_when_its_amount_is_turned_into_a_drives_whole_number() {
        let in_counts = |amount: f64| Ok::<i32, ()>((amount * 10.0).round() as i32);
        for command in AxisCommand::ONE_OF_EACH {
            let of_the_drive = command.try_map(in_counts).unwrap();
            assert_eq!(of_the_drive.feature(), command.feature(), "{command:?}");
            let amount = command.amount().map(|amount| (amount * 10.0).round() as i32);
            assert_eq!(of_the_drive.amount(), amount, "{command:?}");
        }
        let refused = AxisCommand::Speed { speed: 1.0 }.try_map(|_| Err::<i32, _>("no"));
        assert_eq!(refused, Err("no"));
    }

    #[test]
    fn a_move_to_a_position_commands_that_position_and_a_move_by_a_distance_none() {
        let quantities = |command: AxisCommand| {
            let mut found = Vec::new();
            Value::AxisCommand(command).quantities(|quantity, amount| found.push((quantity, amount)));
            found
        };
        let to = AxisCommand::MoveTo {
            position: 20.5,
            direction: None,
        };
        assert_eq!(quantities(to), [(Quantity::Position, 20.5)]);
        assert_eq!(quantities(AxisCommand::MoveBy { distance: 20.0 }), []);
        assert_eq!(quantities(AxisCommand::Stop), []);
    }

    #[test]
    fn a_move_by_a_distance_needs_a_feature_of_its_own_and_not_that_of_a_move_to_a_position() {
        let to = AxisCommand::MoveTo {
            position: 20.0,
            direction: None,
        };
        assert_eq!(to.feature(), Some(AxisFeature::Positioning));
        let by = AxisCommand::MoveBy { distance: 20.0 };
        assert_eq!(by.feature(), Some(AxisFeature::RelativePositioning));
    }
}
