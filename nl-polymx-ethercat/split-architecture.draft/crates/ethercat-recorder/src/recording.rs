//! The file, and the reading of every target at any period of it.
//!
//! A file is gzip of length-delimited messages: the machine's description, then what the server
//! told, as it arrived. That is not always the order of the periods.

use ethercat_grpc::proto::{Description, Reading, Told, Value};
use ethercat_grpc::version;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use prost::Message;
use std::io::{self, BufReader, ErrorKind, Read, Write};

/// The most bytes the length before a message has.
const LONGEST_LENGTH: usize = 10;

#[derive(Clone, PartialEq, Message)]
struct Recorded {
    #[prost(oneof = "Entry", tags = "1, 2, 3, 4")]
    entry: Option<Entry>,
}

#[derive(Clone, PartialEq, prost::Oneof)]
pub(crate) enum Entry {
    #[prost(message, tag = "1")]
    Description(Description),
    #[prost(message, tag = "2")]
    Told(Told),
    /// The server had reached this period.
    #[prost(uint64, tag = "3")]
    Reached(u64),
    /// Why the recording ended. Missing from one that was cut off.
    #[prost(string, tag = "4")]
    Ended(String),
}

pub(crate) struct Writer<W: Write>(pub(crate) GzEncoder<W>);

impl<W: Write> Writer<W> {
    pub(crate) fn new(file: W) -> Writer<W> {
        Writer(GzEncoder::new(file, Compression::default()))
    }

    pub(crate) fn write(&mut self, entry: Entry) -> io::Result<()> {
        self.0.write_all(&Recorded { entry: Some(entry) }.encode_length_delimited_to_vec())
    }

    /// Makes the file readable up to here, whatever becomes of this program.
    pub(crate) fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }

    pub(crate) fn finish(self) -> io::Result<W> {
        self.0.finish()
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ReadError {
    #[error(transparent)]
    File(#[from] io::Error),
    #[error("a message in it is not one of a recording: {0}")]
    Message(#[from] prost::DecodeError),
    #[error("it does not start with a machine's description")]
    NoDescription,
    #[error("it was made with version {0} of the interface, this program has {current}", current = version::current())]
    OtherInterface(String),
    #[error("it has a reading of {0}, which the machine's description does not have")]
    UnknownTarget(String),
    #[error("it ends before every target was read")]
    NothingWhole,
}

/// The next message of the file; `None` at its end, also where that is in the middle of a message.
pub(crate) fn next_entry(file: &mut impl Read) -> Result<Option<Entry>, ReadError> {
    match next_message(file) {
        Ok(message) => Ok(Recorded::decode(message.as_slice())?.entry),
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn next_message(file: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut length = Vec::with_capacity(LONGEST_LENGTH);
    while length.last().is_none_or(|byte| byte & 0x80 != 0) && length.len() < LONGEST_LENGTH {
        let mut byte = [0];
        file.read_exact(&mut byte)?;
        length.extend(byte);
    }
    let length = prost::decode_length_delimiter(length.as_slice())?;
    let mut message = Vec::new();
    match file.take(length as u64).read_to_end(&mut message)? == length {
        true => Ok(message),
        false => Err(ErrorKind::UnexpectedEof.into()),
    }
}

/// Up to which period the exchanges with the ring carried a value, as far as one reading tells: a
/// value that was fresh when it was read is taken as carried by every exchange after it. `None`
/// where none ever carried it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CarriedUpTo(Option<u64>);

impl CarriedUpTo {
    pub(crate) fn of(told: &Told) -> CarriedUpTo {
        let fresh_at = told.reading.and_then(|reading| reading.fresh_at);
        CarriedUpTo(fresh_at.map(|fresh_at| if fresh_at == told.period { u64::MAX } else { fresh_at }))
    }

    /// The `fresh_at` of a reading of this period.
    pub(crate) fn fresh_at(self, period: u64) -> Option<u64> {
        self.0.map(|carried| carried.min(period))
    }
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

/// A recording, whole in memory.
pub struct Recording {
    pub description: Description,
    /// The first period every target was read by, and the last one the recording tells of.
    pub start: u64,
    pub end: u64,
    /// Why it ended; `None` where it was cut off.
    pub ended: Option<String>,
    /// Per target of the description, by period.
    kept: Vec<Vec<Kept>>,
}

impl Recording {
    pub fn read(file: impl Read) -> Result<Recording, ReadError> {
        let mut file = BufReader::new(GzDecoder::new(file));
        let Some(Entry::Description(description)) = next_entry(&mut file)? else {
            return Err(ReadError::NoDescription);
        };
        if !version::compatible(&description.interface_version, version::current()) {
            return Err(ReadError::OtherInterface(description.interface_version));
        }
        let places = description.targets.iter().zip(0..).map(|(target, place)| (target.name.clone(), place));
        let places: std::collections::HashMap<String, usize> = places.collect();
        let mut kept: Vec<Vec<Kept>> = description.targets.iter().map(|_| Vec::new()).collect();
        let (mut end, mut ended) = (0, None);
        while let Some(entry) = next_entry(&mut file)? {
            match entry {
                Entry::Told(told) => {
                    let Some(place) = places.get(&told.target) else {
                        return Err(ReadError::UnknownTarget(told.target));
                    };
                    end = end.max(told.period);
                    let value = told.reading.and_then(|reading| reading.value);
                    kept[*place].push(Kept { from: told.period, value, carried: CarriedUpTo::of(&told) });
                }
                Entry::Reached(period) => end = end.max(period),
                Entry::Ended(why) => ended = Some(why),
                Entry::Description(_) => return Err(ReadError::NoDescription),
            }
        }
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
        Ok(Recording { description, start, end, ended, kept })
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
