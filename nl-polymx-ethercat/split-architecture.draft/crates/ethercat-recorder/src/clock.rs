//! Where the playback is, and the controls that change it.

use ethercat_grpc::proto::{Float, Kind, Limit, Quantity, Reading, Reason, Target, Value, value::Is};
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

/// How many times as fast as recorded.
const SPEEDS: RangeInclusive<f64> = 0.1..=100.0;

/// The targets a playback has beside the recorded ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Playing,
    /// In seconds from the start of the recording.
    Position,
    Speed,
}

impl Control {
    pub const ALL: [Control; 3] = [Control::Playing, Control::Position, Control::Speed];

    pub fn name(self) -> &'static str {
        match self {
            Control::Playing => "Replay.playing",
            Control::Position => "Replay.position",
            Control::Speed => "Replay.speed",
        }
    }
}

/// Where the playback is at one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Moment {
    /// The period of the recording that is shown.
    pub recorded: u64,
    /// How far the periods clients are told are ahead of the recorded ones. A client drops a reading
    /// of a lower period than it has, so they rise, also where the recorded ones do not.
    pub ahead: u64,
    /// How many times the playback went to another position than the next.
    pub jumps: u64,
    playing: bool,
    position: f64,
    speed: f64,
}

impl Moment {
    /// The period clients are told.
    pub(crate) fn period(&self) -> u64 {
        self.recorded + self.ahead
    }

    /// A reading of the recording as clients are told it: as old as it was.
    pub(crate) fn shown(&self, recorded: Reading) -> Reading {
        Reading { fresh_at: recorded.fresh_at.map(|fresh_at| fresh_at + self.ahead), ..recorded }
    }

    pub(crate) fn of(&self, control: Control) -> Reading {
        let is = match control {
            Control::Playing => Is::Boolean(self.playing),
            Control::Position => Is::Float(Float { value: Some(self.position) }),
            Control::Speed => Is::Float(Float { value: Some(self.speed) }),
        };
        Reading { value: Some(Value { is: Some(is) }), fresh_at: Some(self.period()) }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Clock {
    /// The recording's first period, and the periods after it.
    start: u64,
    length: f64,
    period: Duration,
    /// Where the playback was at `since`, in periods from the start.
    at: f64,
    since: Instant,
    playing: bool,
    speed: f64,
    ahead: u64,
    jumps: u64,
}

impl Clock {
    /// Plays from the start, from `now` on.
    pub(crate) fn new((start, end): (u64, u64), period: Duration, now: Instant) -> Clock {
        let length = (end - start) as f64;
        Clock { start, length, period, at: 0.0, since: now, playing: true, speed: 1.0, ahead: 0, jumps: 0 }
    }

    fn at(&self, now: Instant) -> f64 {
        let passed = now.saturating_duration_since(self.since).div_duration_f64(self.period);
        let played = if self.playing { passed * self.speed } else { 0.0 };
        (self.at + played).min(self.length)
    }

    pub(crate) fn moment(&self, now: Instant) -> Moment {
        let at = self.at(now);
        Moment {
            recorded: self.start + at as u64,
            ahead: self.ahead,
            jumps: self.jumps,
            playing: self.playing && at < self.length,
            position: at.floor() * self.period.as_secs_f64(),
            speed: self.speed,
        }
    }

    /// The control as clients are told of it.
    pub(crate) fn described(&self, control: Control) -> Target {
        let (kind, unit, limits) = match control {
            Control::Playing => (Kind::Boolean, None, None),
            Control::Position => (Kind::Float, Some("s"), Some(self.positions())),
            Control::Speed => (Kind::Float, None, Some(SPEEDS)),
        };
        let limit = |limits: RangeInclusive<f64>| Limit {
            quantity: Quantity::Value.into(),
            min: Some(*limits.start()),
            max: Some(*limits.end()),
        };
        Target {
            name: control.name().to_owned(),
            kind: kind.into(),
            r#virtual: true,
            limits: limits.map(limit).into_iter().collect(),
            unit: unit.map(str::to_owned),
            display_group: Some("Replay".to_owned()),
            writable: true,
            ..Target::default()
        }
    }

    fn positions(&self) -> RangeInclusive<f64> {
        0.0..=self.length * self.period.as_secs_f64()
    }

    /// Carries out a command to a control. Played at the end, the recording starts over.
    pub(crate) fn command(&mut self, control: Control, value: Is, now: Instant) -> Result<(), Reason> {
        let before = self.moment(now);
        let mut next = Clock { at: self.at(now), since: now, playing: before.playing, ..self.clone() };
        match (control, value) {
            (Control::Playing, Is::Boolean(playing)) => {
                next.playing = playing;
                if playing && next.at == next.length {
                    next.at = 0.0;
                    next.jumps += 1;
                }
            }
            (Control::Position, Is::Float(Float { value: Some(position) })) if self.positions().contains(&position) => {
                next.at = (position / self.period.as_secs_f64()).round().min(self.length);
                next.jumps += 1;
            }
            (Control::Speed, Is::Float(Float { value: Some(speed) })) if SPEEDS.contains(&speed) => next.speed = speed,
            (Control::Position | Control::Speed, Is::Float(_)) => return Err(Reason::OutOfRange),
            _ => return Err(Reason::WrongValueKind),
        }
        // At least one further, so that a reading from before the command does not replace one after it.
        next.ahead += 1 + before.recorded.saturating_sub(next.moment(now).recorded);
        *self = next;
        Ok(())
    }
}
