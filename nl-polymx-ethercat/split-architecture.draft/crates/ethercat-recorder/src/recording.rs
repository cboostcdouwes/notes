//! A recording read, and the reading of every target at any period of it.

use crate::lines::LEFT_OUT;
use crate::readings::{CarriedUpTo, MACHINE, REACHED, READS, from_json, read_line};
use crate::ring_lines::{RingLine, RingLines};
use ethercat_grpc::proto::{Description, Reading, Value};
use ethercat_grpc::version;
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, ErrorKind, Read};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ReadError {
    #[error(transparent)]
    File(#[from] io::Error),
    #[error("this is no line of a recording: {0:?}")]
    Line(String),
    #[error("the description of the machine in it: {0}")]
    Description(#[from] serde_json::Error),
    #[error("it ends before the server had clients")]
    NoDescription,
    #[error("it was made with version {0} of the interface, this program has {current}", current = version::current())]
    OtherInterface(String),
    #[error("it ends before every target was read")]
    NothingWhole,
}

/// What a target reads from one period on.
struct Kept {
    from: u64,
    value: Option<Value>,
    carried: CarriedUpTo,
}

impl Kept {
    fn reading(&self, period: u64) -> Reading {
        Reading { value: self.value, fresh_at: self.carried.fresh_at(period) }
    }
}

/// The machine, and what each of its targets read.
struct Machine {
    description: Description,
    places: HashMap<String, usize>,
    /// Per target of the description, by period.
    kept: Vec<Vec<Kept>>,
}

impl Machine {
    fn described(json: &str) -> Result<Machine, ReadError> {
        let description = from_json(json)?;
        if !version::compatible(&description.interface_version, version::current()) {
            return Err(ReadError::OtherInterface(description.interface_version));
        }
        let places = description.targets.iter().zip(0..).map(|(target, place)| (target.name.clone(), place));
        let kept = description.targets.iter().map(|_| Vec::new()).collect();
        Ok(Machine { places: places.collect(), kept, description })
    }

    /// Keeps what follows [`READS`] in a line. `None` where that is no reading of this machine.
    fn keep(&mut self, text: &str, period: u64) -> Option<()> {
        let (name, reading) = read_line(text, period)?;
        let carried = CarriedUpTo::of(&reading, period);
        self.kept[*self.places.get(name)?].push(Kept { from: period, value: reading.value, carried });
        Some(())
    }
}

/// A recording, whole in memory.
pub struct Recording {
    pub description: Description,
    /// The first period every target was read by, and the last one the clients' readings reach.
    pub start: u64,
    pub end: u64,
    /// How many lines are missing at least, because the recorder could not keep up.
    pub left_out: u64,
    /// Per target of the description, by period.
    kept: Vec<Vec<Kept>>,
    pub(crate) ring: RingLines,
}

impl Recording {
    /// Reads a recording, also one that was cut off.
    pub fn read(file: impl Read) -> Result<Recording, ReadError> {
        let mut file = BufReader::new(GzDecoder::new(file));
        let (mut machine, mut ring) = (None::<Machine>, Vec::new());
        let (mut end, mut left_out) = (0, 0);
        let mut line = String::new();
        loop {
            line.clear();
            match file.read_line(&mut line) {
                Err(error) if error.kind() != ErrorKind::UnexpectedEof => return Err(error.into()),
                _ => {}
            }
            // Without its end, a line was cut off.
            let Some(text) = line.strip_suffix('\n') else { break };
            let no_line = || ReadError::Line(text.to_owned());
            let (period, rest) = text.split_once(' ').ok_or_else(no_line)?;
            let period = period.parse().map_err(|_| no_line())?;
            let (about, what) = rest.split_once(' ').ok_or_else(no_line)?;
            let (call, text_of_it) = what.split_once(' ').unwrap_or((what, ""));
            match (about, call) {
                ("-", MACHINE) => machine = Some(Machine::described(text_of_it)?),
                ("-", READS) => {
                    machine.as_mut().and_then(|machine| machine.keep(text_of_it, period)).ok_or_else(no_line)?;
                    end = end.max(period);
                }
                ("-", REACHED) => end = end.max(period),
                ("-", LEFT_OUT) => left_out += text_of_it.parse::<u64>().map_err(|_| no_line())?,
                _ => ring.push(RingLine { period, text: text.to_owned() }),
            }
        }
        let Machine { description, mut kept, .. } = machine.ok_or(ReadError::NoDescription)?;
        for kept in &mut kept {
            // Stable: several changes in one period stay in their order.
            kept.sort_by_key(|kept| kept.from);
            // A reading that was not fresh tells since when, which is before it was read.
            for place in 1..kept.len() {
                let CarriedUpTo(carried) = kept[place].carried;
                let before = &mut kept[place - 1].carried;
                *before = CarriedUpTo(before.0.map(|before| carried.map_or(before, |carried| before.min(carried))));
            }
        }
        let first = |kept: &Vec<Kept>| kept.first().map(|first| first.from);
        let firsts: Option<Vec<u64>> = kept.iter().map(first).collect();
        let start = firsts.and_then(|firsts| firsts.into_iter().max()).ok_or(ReadError::NothingWhole)?;
        Ok(Recording { description, start, end, left_out, kept, ring: RingLines::new(ring) })
    }

    /// The reading of a target, by its place in the description, in a period from the start on.
    pub fn reading(&self, target: usize, period: u64) -> Reading {
        let kept = &self.kept[target];
        kept[kept.partition_point(|kept| kept.from <= period) - 1].reading(period)
    }

    /// What was told of a target after one period up to and with another, each with its period.
    pub(crate) fn told(&self, target: usize, after: u64, up_to: u64) -> impl Iterator<Item = (u64, Reading)> {
        let kept = &self.kept[target];
        let period = |period| kept.partition_point(|kept| kept.from <= period);
        kept[period(after)..period(up_to)].iter().map(|kept| (kept.from, kept.reading(kept.from)))
    }
}
