//! What the machine's clients read, as lines: every change of every target, and since when a value is
//! no longer fresh.

use crate::lines::Lines;
use ethercat_frontend::{Clients, FollowedReadings, Told};
use ethercat_grpc::proto::{AxisState, Description, Float, Reading, Value, value::Is};
use ethercat_grpc::{DESCRIPTOR_SET, described};
use ethercat_port::TargetId;
use prost::Message;
use prost_reflect::prost::Message as _;
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor};
use std::collections::HashMap;
use std::fmt::{self, Display};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::{MissedTickBehavior, interval, timeout};

/// The machine's description, as the interface's JSON.
pub(crate) const MACHINE: &str = "machine";
/// A target has another reading than in the line before, or an older one.
pub(crate) const READS: &str = "reads";
/// The clients' readings are in the file up to this period.
pub(crate) const REACHED: &str = "reached";

/// What stands for a sensor that exchanges and has no measurement.
const NO_MEASUREMENT: &str = "no-measurement";
const NO_VALUE: &str = "no-value";

/// How often every target is read. A follow does not tell that a target is no longer fresh; only a
/// reading does.
const READ_EVERY: Duration = Duration::from_millis(100);

/// Up to which period the exchanges with the ring carried a value, as far as one reading tells: a
/// value that was fresh when it was read is taken as carried by every exchange after it. `None`
/// where none ever carried it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CarriedUpTo(pub(crate) Option<u64>);

impl CarriedUpTo {
    pub(crate) fn of(reading: &Reading, period: u64) -> CarriedUpTo {
        CarriedUpTo(reading.fresh_at.map(|fresh_at| if fresh_at == period { u64::MAX } else { fresh_at }))
    }

    /// The `fresh_at` of a reading of this period.
    pub(crate) fn fresh_at(self, period: u64) -> Option<u64> {
        self.0.map(|carried| carried.min(period))
    }
}

/// What is recorded of what clients can read: every reading a follow tells, and of the readings of
/// all targets those that say something else about freshness than the recording does.
#[derive(Default)]
pub(crate) struct Recorded {
    carried: HashMap<TargetId, CarriedUpTo>,
}

impl Recorded {
    pub(crate) fn followed(&mut self, target: TargetId, reading: &Reading, period: u64) {
        self.carried.insert(target, CarriedUpTo::of(reading, period));
    }

    /// Whether a reading of a target that was not followed is to be recorded too.
    pub(crate) fn is_news(&mut self, target: TargetId, reading: &Reading, period: u64) -> bool {
        let recorded = self.carried.get(&target).map(|carried| carried.fresh_at(period));
        let news = recorded != Some(reading.fresh_at);
        if news {
            self.followed(target, reading, period);
        }
        news
    }
}

/// Records until the realtime part ends. Asked to end before, it ends once no more is told.
pub(crate) async fn record(clients: Clients, lines: Lines, mut asked_to_end: oneshot::Receiver<()>) {
    let machine = described(&clients);
    let names: Vec<String> = machine.targets.iter().map(|target| target.name.clone()).collect();
    let targets: Vec<TargetId> = (0..).take(names.len()).collect();
    let mut readings = Readings { clients, targets, names, recorded: Recorded::default(), lines };
    readings.lines.add('-', format_args!("{MACHINE} {}", as_json(&machine)));
    readings.lines.hand_over();

    let mut every = interval(READ_EVERY);
    every.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut followed = readings.follow();
    loop {
        tokio::select! {
            told = followed.next() => match told {
                Some(told) => readings.followed(told),
                None if followed.fell_behind() => {
                    readings.lines.lost_some();
                    followed = readings.follow();
                }
                None => break,
            },
            _ = every.tick() => readings.read_all(),
            _ = &mut asked_to_end => break,
        }
    }
    while let Ok(Some(told)) = timeout(READ_EVERY, followed.next()).await {
        readings.followed(told);
    }
    readings.read_all();
}

struct Readings {
    clients: Clients,
    targets: Vec<TargetId>,
    /// By target.
    names: Vec<String>,
    recorded: Recorded,
    lines: Lines,
}

impl Readings {
    fn follow(&self) -> FollowedReadings {
        self.clients.follow(&self.targets, Duration::ZERO)
    }

    fn followed(&mut self, Told { target, reading, period }: Told) {
        let reading = ethercat_grpc::reading(reading);
        self.recorded.followed(target, &reading, period);
        self.add(target, &reading, period);
        self.lines.hand_over();
    }

    fn read_all(&mut self) {
        let (period, readings) = self.clients.readings(&self.targets);
        for (target, reading) in (0..).zip(readings) {
            let reading = ethercat_grpc::reading(reading.expect("the front end has every target it describes"));
            if self.recorded.is_news(target, &reading, period) {
                self.add(target, &reading, period);
            }
        }
        self.lines.add_of(period, '-', format_args!("{REACHED}"));
        self.lines.hand_over();
    }

    fn add(&mut self, target: TargetId, reading: &Reading, period: u64) {
        let name = &self.names[usize::from(target)];
        self.lines.add_of(period, '-', format_args!("{}", ReadingLine { name, reading, period }));
    }
}

/// What a line tells of a target. The value and its age never hold the mark before them, so a name
/// may be any.
pub(crate) struct ReadingLine<'a> {
    pub(crate) name: &'a str,
    pub(crate) reading: &'a Reading,
    pub(crate) period: u64,
}

const IS: &str = " = ";
const CARRIED_IN: &str = " carried-in ";
const NEVER_CARRIED: &str = " never-carried";

impl Display for ReadingLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{READS} {}{IS}", self.name)?;
        match self.reading.value.and_then(|value| value.is) {
            Some(Is::Boolean(level)) => write!(f, "{level}")?,
            Some(Is::Integer(number)) => write!(f, "{number}")?,
            // With a point or an exponent, also where it is whole.
            Some(Is::Float(Float { value: Some(number) })) => write!(f, "{number:?}")?,
            Some(Is::Float(Float { value: None })) => f.write_str(NO_MEASUREMENT)?,
            Some(Is::Axis(state)) => f.write_str(AxisState::try_from(state).unwrap_or_default().as_str_name())?,
            Some(Is::AxisCommand(_)) | None => f.write_str(NO_VALUE)?,
        }
        match self.reading.fresh_at {
            Some(fresh_at) if fresh_at == self.period => Ok(()),
            Some(fresh_at) => write!(f, "{CARRIED_IN}{fresh_at}"),
            None => f.write_str(NEVER_CARRIED),
        }
    }
}

/// The target and the reading in what follows [`READS`] in a line of this period.
pub(crate) fn read_line(text: &str, period: u64) -> Option<(&str, Reading)> {
    let (name, text) = text.rsplit_once(IS)?;
    let (value, fresh_at) = if let Some(value) = text.strip_suffix(NEVER_CARRIED) {
        (value, None)
    } else if let Some((value, fresh_at)) = text.split_once(CARRIED_IN) {
        (value, Some(fresh_at.parse().ok()?))
    } else {
        (text, Some(period))
    };
    let float = |value| Some(Is::Float(Float { value }));
    let is = match value {
        NO_VALUE => None,
        NO_MEASUREMENT => float(None),
        "true" => Some(Is::Boolean(true)),
        "false" => Some(Is::Boolean(false)),
        number if number.parse::<i64>().is_ok() => number.parse().ok().map(Is::Integer),
        number if number.parse::<f64>().is_ok() => float(number.parse().ok()),
        state => Some(Is::Axis(AxisState::from_str_name(state)?.into())),
    };
    Some((name, Reading { value: is.map(|is| Value { is: Some(is) }), fresh_at }))
}

fn description_message() -> MessageDescriptor {
    let interface = DescriptorPool::decode(DESCRIPTOR_SET).expect("the build wrote it");
    interface.get_message_by_name("ethercat.v1.Description").expect("the interface describes its machine")
}

pub(crate) fn as_json(machine: &Description) -> String {
    let machine = DynamicMessage::decode(description_message(), machine.encode_to_vec().as_slice());
    serde_json::to_string(&machine.expect("both are of one proto file")).expect("every message has its JSON")
}

pub(crate) fn from_json(text: &str) -> Result<Description, serde_json::Error> {
    let mut json = serde_json::Deserializer::from_str(text);
    let machine = DynamicMessage::deserialize(description_message(), &mut json)?;
    Ok(Description::decode(machine.encode_to_vec().as_slice()).expect("both are of one proto file"))
}
