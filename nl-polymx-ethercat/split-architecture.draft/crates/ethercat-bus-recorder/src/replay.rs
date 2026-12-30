//! Gives a recording's calls to the drivers of this build, without a ring, and compares what they
//! answer and send with what the recorded ones did.
//!
//! The drives' answers are the recorded ones whatever the driver sends: past a difference the
//! recording no longer tells how the drive would have gone on.

use crate::driver_calls::{answer, bytes_of, command_of, hex};
use crate::driver_recording::driver_name;
use ethercat_machine_file::Machine;
use ethercat_realtime::{
    BusError, Config, DriversAlone, Identity, MailboxError, Moment, MoveRates, SdoError, Startup,
    drivers_alone,
};
use std::collections::BTreeMap;
use std::fmt;

/// What the replayed drivers did otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Otherwise {
    /// The line of the recording.
    pub line: usize,
    pub driver: String,
    /// The period it was in; `None` in a set-up of the ring.
    pub period: Option<u64>,
    pub recorded: String,
    pub replayed: String,
}

#[derive(Debug, Default)]
pub struct Replayed {
    /// The process images compared, per driver.
    pub sent: BTreeMap<String, usize>,
    /// The commands given, per driver and by name.
    pub commands: BTreeMap<String, BTreeMap<String, usize>>,
    pub otherwise: Vec<Otherwise>,
    /// Calls the recording says it lacks.
    pub left_out: u64,
    /// The recording with what the replayed drivers sent.
    pub text: String,
}

/// One driver of the recording.
struct Driver {
    position: u16,
    /// What the ring granted, as the driver last asked for it.
    image_sizes: (usize, usize),
    outputs: Vec<u8>,
    period: Option<u64>,
}

/// What a recorded call of a set-up is answered with: the drive's own answer, by what was asked.
struct RecordedAnswers<'a> {
    identity: Identity,
    image_sizes: (usize, usize),
    /// Every recorded call as asked, with its answer, in order. A call is taken once.
    calls: Vec<(String, &'a str)>,
    /// What the driver asked that the recorded one did not.
    not_recorded: Vec<String>,
}

impl RecordedAnswers<'_> {
    fn none_yet() -> Self {
        RecordedAnswers {
            identity: Identity { name: String::new(), vendor: 0, product: 0, revision: 0 },
            image_sizes: (0, 0),
            calls: Vec::new(),
            not_recorded: Vec::new(),
        }
    }

    fn take(&mut self, asked: String) -> Option<String> {
        let found = self.calls.iter().position(|(call, _)| *call == asked);
        match found {
            Some(at) => Some(self.calls.remove(at).1.to_owned()),
            None => {
                self.not_recorded.push(asked);
                None
            }
        }
    }
}

/// The error a mailbox transfer was recorded with.
fn mailbox_error(answer: &str) -> MailboxError {
    let abort = answer.strip_prefix("abort ").and_then(|code| u32::from_str_radix(code, 16).ok());
    abort.map_or_else(|| MailboxError::Bus(answer.to_owned()), MailboxError::Abort)
}

impl Startup for RecordedAnswers<'_> {
    fn log(&mut self, _: tracing::Level, _: fmt::Arguments) {}

    /// Not recorded: the drives' drivers do not ask for it.
    fn identity(&self) -> &Identity {
        &self.identity
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, MailboxError> {
        let answer = self
            .take(format!("sdo-read {index:04x} {sub:02x}"))
            .ok_or_else(|| MailboxError::Bus("not in the recording".into()))?;
        let bytes = answer.strip_prefix("ok ").and_then(bytes_of);
        bytes.ok_or_else(|| mailbox_error(&answer))
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), MailboxError> {
        match self.take(format!("sdo-write {index:04x} {sub:02x} {}", hex(data))) {
            Some(answer) if answer != "ok" => Err(mailbox_error(&answer)),
            _ => Ok(()),
        }
    }

    fn register_write(&mut self, address: u16, data: &[u8]) -> Result<(), BusError> {
        match self.take(format!("register-write {address:04x} {}", hex(data))) {
            Some(answer) if answer != "ok" => Err(BusError(answer)),
            _ => Ok(()),
        }
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.image_sizes
    }
}

/// Replays `recording` with the drivers of `config`, which is made of `file`.
pub fn replay(recording: &str, file: &Machine, config: Config) -> Result<Replayed, String> {
    let mut drivers = drivers_alone(config).map_err(|error| error.to_string())?;
    let mut of_the_recording: BTreeMap<String, Driver> = BTreeMap::new();
    let mut before: BTreeMap<&str, usize> = BTreeMap::new();
    for device in &file.devices {
        let nth = before.entry(&device.model).or_default();
        let driver = Driver { position: device.position, image_sizes: (0, 0), outputs: Vec::new(), period: None };
        of_the_recording.insert(driver_name(&device.model, *nth), driver);
        *nth += 1;
    }
    let mut replayed = Replayed::default();
    // A killed server may have left half a line.
    let whole = recording.rfind('\n').map_or("", |end| &recording[..=end]);
    let mut lines = whole.lines().enumerate().map(|(at, line)| (at + 1, line));
    // Per driver, the set-up whose calls are being read.
    let mut set_ups: BTreeMap<String, (Moment, RecordedAnswers)> = BTreeMap::new();
    while let Some((number, line)) = lines.next() {
        let unreadable = || format!("line {number} can't be read: {line}");
        let (name, call) = line.split_once(' ').ok_or_else(unreadable)?;
        let driver = of_the_recording
            .get_mut(name)
            .ok_or_else(|| format!("line {number}: the machine file has no {name}"))?;
        let read = Line { number, name, call };
        let said = read.replay(driver, &mut drivers, &mut set_ups, &mut replayed);
        let said = said.ok_or_else(unreadable)?;
        replayed.text.push_str(&format!("{name} {said}\n"));
    }
    Ok(replayed)
}

struct Line<'a> {
    number: usize,
    name: &'a str,
    call: &'a str,
}

impl<'a> Line<'a> {
    /// The line with what the replayed driver answered; `None` where it can't be read.
    fn replay(
        &self,
        driver: &mut Driver,
        drivers: &mut DriversAlone,
        set_ups: &mut BTreeMap<String, (Moment, RecordedAnswers<'a>)>,
        replayed: &mut Replayed,
    ) -> Option<String> {
        let (asked, recorded) = match self.call.split_once(" -> ") {
            Some((asked, recorded)) => (asked, recorded),
            None => (self.call, ""),
        };
        let words: Vec<&str> = asked.split(' ').collect();
        let mut compare = |period, recorded: &str, now: &str| {
            if recorded != now {
                replayed.otherwise.push(Otherwise {
                    line: self.number,
                    driver: self.name.to_owned(),
                    period,
                    recorded: recorded.to_owned(),
                    replayed: now.to_owned(),
                });
            }
        };
        match words[..] {
            ["startup", moment] => {
                let moments = [Moment::PreOp, Moment::BeforeSafeOp, Moment::Op];
                let moment = moments.into_iter().find(|known| format!("{known:?}") == moment)?;
                if moment == Moment::PreOp {
                    drivers.set_up_anew(driver.position);
                    driver.outputs.clear();
                }
                driver.period = None;
                set_ups.insert(self.name.to_owned(), (moment, RecordedAnswers::none_yet()));
            }
            ["image-sizes"] => {
                let (inputs, outputs) = recorded.split_once(' ')?;
                driver.image_sizes = (inputs.parse().ok()?, outputs.parse().ok()?);
            }
            ["sdo-read" | "sdo-write" | "register-write", ..] => {
                set_ups.get_mut(self.name)?.1.calls.push((asked.to_owned(), recorded));
            }
            ["startup-ends"] => {
                let (moment, mut answers) = set_ups.remove(self.name)?;
                answers.image_sizes = driver.image_sizes;
                let now = answer(&drivers.startup(driver.position, moment, &mut answers));
                compare(None, recorded, &now);
                for (asked, _) in &answers.calls {
                    compare(None, asked, "not asked");
                }
                for asked in &answers.not_recorded {
                    compare(None, "not asked", asked);
                }
                return Some(format!("startup-ends -> {now}"));
            }
            ["decode", period, inputs] => {
                let period = period.parse().ok()?;
                driver.period = Some(period);
                drivers.decode(driver.position, period, &bytes_of(inputs)?);
            }
            ["sdo-done", period, index, sub] => {
                let bytes = recorded.strip_prefix("ok ").and_then(bytes_of);
                let came = match (&bytes, recorded) {
                    (Some(bytes), _) => Ok(&bytes[..]),
                    (None, "too-long") => Err(SdoError::TooLong),
                    (None, "bus") => Err(SdoError::Bus),
                    (None, abort) => {
                        let code = u32::from_str_radix(abort.strip_prefix("abort ")?, 16);
                        Err(SdoError::Abort(code.ok()?))
                    }
                };
                let index = u16::from_str_radix(index, 16).ok()?;
                let sub = u8::from_str_radix(sub, 16).ok()?;
                drivers.sdo_done(driver.position, period.parse().ok()?, index, sub, came);
            }
            ["apply", period, target, speed, acceleration, ref command @ ..] => {
                let period = period.parse().ok()?;
                driver.period = Some(period);
                let rates = match (speed, acceleration) {
                    ("-", "-") => None,
                    (speed, acceleration) => Some(MoveRates {
                        speed: speed.parse().ok()?,
                        acceleration: acceleration.parse().ok()?,
                    }),
                };
                let (target, value) = (target.parse().ok()?, command_of(command)?);
                let now = answer(&drivers.apply(driver.position, period, target, value, rates));
                compare(Some(period), &format!("{asked} -> {recorded}"), &format!("{asked} -> {now}"));
                let given = replayed.commands.entry(self.name.to_owned()).or_default();
                *given.entry(command.first()?.to_string()).or_default() += 1;
                return Some(format!("{asked} -> {now}"));
            }
            ["encode", outputs] => {
                driver.outputs.resize(bytes_of(outputs)?.len(), 0);
                drivers.encode(driver.position, &mut driver.outputs);
                let now = hex(&driver.outputs);
                compare(driver.period, outputs, &now);
                *replayed.sent.entry(self.name.to_owned()).or_default() += 1;
                return Some(format!("encode {now}"));
            }
            ["left-out", calls] => replayed.left_out += calls.parse::<u64>().ok()?,
            _ => return None,
        }
        Some(self.call.to_owned())
    }
}

/// How many differences a printed replay lists.
const LISTED: usize = 40;

impl fmt::Display for Replayed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (driver, sent) in &self.sent {
            write!(f, "{driver}: {sent} output images; commands:")?;
            let given = self.commands.get(driver).into_iter().flatten();
            given.into_iter().try_for_each(|(name, count)| write!(f, " {count} {name}"))?;
            writeln!(f)?;
        }
        if self.left_out > 0 {
            writeln!(f, "the recording lacks {} calls: the drivers may differ after them", self.left_out)?;
        }
        for Otherwise { line, driver, period, recorded, replayed } in self.otherwise.iter().take(LISTED) {
            let period = period.map_or("set-up".to_owned(), |period| format!("period {period}"));
            writeln!(f, "line {line}, {driver}, {period}\n  recorded: {recorded}\n  replayed: {replayed}")?;
        }
        writeln!(f, "{} difference(s)", self.otherwise.len())
    }
}
