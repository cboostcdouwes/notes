//! Compares two recordings. The calls outside the exchanges must be the same calls in the same
//! order with the same data and answers. The exchanges are compared coarsely: a real device
//! answers later than a simulated one, so only the order of each position's distinct input
//! images counts.

use crate::record::{Call, Hex, Record, Trace};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// `None` for a call to the whole ring.
    pub position: Option<u16>,
    /// What the device at the position called itself in the discovery; both names when the
    /// recordings disagree.
    pub device: Option<String>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// The same call at the same point of the start, with other data written or another answer.
    Answer { a: Call, b: Call },
    /// A call only one recording has at this point of the start.
    Only { side: Side, call: Call },
    /// The position's distinct input images, in the order each recording saw them.
    Inputs { a: Vec<Vec<u8>>, b: Vec<Vec<u8>> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// In the order of the start; the exchanges' differences last, in ring order.
    pub differences: Vec<Difference>,
    /// Whether a recording held exchanges, which are compared coarsely.
    pub coarse: bool,
}

/// The records outside the exchanges, in order.
fn start(trace: &Trace) -> Vec<&Record> {
    let cyclic = |record: &&Record| {
        matches!(
            record.call,
            Call::Exchange(_) | Call::Outputs(_) | Call::Inputs(_)
        )
    };
    trace
        .records
        .iter()
        .filter(|record| !cyclic(record))
        .collect()
}

/// Pairs the records that are the same call, keeping both orders, so that a call only one side
/// has doesn't shift every record after it: a longest common subsequence over position and
/// [`Call::name`].
fn align<'a>(a: &[&'a Record], b: &[&'a Record]) -> Vec<(Option<&'a Record>, Option<&'a Record>)> {
    let key = |record: &&Record| (record.position, record.call.name());
    let (a_keys, b_keys): (Vec<_>, Vec<_>) =
        (a.iter().map(key).collect(), b.iter().map(key).collect());
    // common[i][j]: how many pairs the records from a[i] and b[j] on can form.
    let mut common = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            common[i][j] = match a_keys[i] == b_keys[j] {
                true => common[i + 1][j + 1] + 1,
                false => common[i + 1][j].max(common[i][j + 1]),
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a_keys[i] == b_keys[j] {
            pairs.push((Some(a[i]), Some(b[j])));
            (i, j) = (i + 1, j + 1);
        } else if common[i + 1][j] >= common[i][j + 1] {
            pairs.push((Some(a[i]), None));
            i += 1;
        } else {
            pairs.push((None, Some(b[j])));
            j += 1;
        }
    }
    pairs.extend(a[i..].iter().map(|record| (Some(*record), None)));
    pairs.extend(b[j..].iter().map(|record| (None, Some(*record))));
    pairs
}

/// Per ring position its input images in order, without the repeats of the one before.
fn distinct_inputs(trace: &Trace) -> BTreeMap<u16, Vec<&[u8]>> {
    let mut distinct: BTreeMap<u16, Vec<&[u8]>> = BTreeMap::new();
    for record in &trace.records {
        if let (Some(position), Call::Inputs(image)) = (record.position, &record.call) {
            let images = distinct.entry(position).or_default();
            if images.last() != Some(&image.as_slice()) {
                images.push(image);
            }
        }
    }
    distinct
}

pub fn compare(a: &Trace, b: &Trace) -> Comparison {
    let device = |position: Option<u16>| {
        let position = position?;
        match (a.device(position), b.device(position)) {
            (Some(a), Some(b)) if a != b => Some(format!("{a} / {b}")),
            (a, b) => a.or(b).map(str::to_owned),
        }
    };
    let difference = |position, kind| Difference {
        position,
        device: device(position),
        kind,
    };

    let mut differences = Vec::new();
    for pair in align(&start(a), &start(b)) {
        let (position, kind) = match pair {
            (Some(a), Some(b)) if a == b => continue,
            (Some(a), Some(b)) => {
                let kind = Kind::Answer {
                    a: a.call.clone(),
                    b: b.call.clone(),
                };
                (a.position, kind)
            }
            (Some(only), None) => {
                let call = only.call.clone();
                (
                    only.position,
                    Kind::Only {
                        side: Side::A,
                        call,
                    },
                )
            }
            (None, Some(only)) => {
                let call = only.call.clone();
                (
                    only.position,
                    Kind::Only {
                        side: Side::B,
                        call,
                    },
                )
            }
            (None, None) => continue,
        };
        differences.push(difference(position, kind));
    }

    let (a_inputs, b_inputs) = (distinct_inputs(a), distinct_inputs(b));
    let positions: BTreeSet<u16> = a_inputs.keys().chain(b_inputs.keys()).copied().collect();
    for position in positions {
        let (a, b) = (a_inputs.get(&position), b_inputs.get(&position));
        if a != b {
            let owned = |images: Option<&Vec<&[u8]>>| {
                images
                    .into_iter()
                    .flatten()
                    .map(|image| image.to_vec())
                    .collect()
            };
            let kind = Kind::Inputs {
                a: owned(a),
                b: owned(b),
            };
            differences.push(difference(Some(position), kind));
        }
    }

    Comparison {
        differences,
        coarse: a.exchanges() + b.exchanges() > 0,
    }
}

impl Display for Difference {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match (self.position, &self.device) {
            (Some(position), Some(device)) => write!(f, "position {position} ({device}): ")?,
            (Some(position), None) => write!(f, "position {position}: ")?,
            (None, _) => f.write_str("ring: ")?,
        }
        match &self.kind {
            Kind::Answer { a, b } => {
                writeln!(f, "{}", a.name())?;
                writeln!(f, "  a: {}", a.rest())?;
                write!(f, "  b: {}", b.rest())
            }
            Kind::Only { side, call } => {
                let side = match side {
                    Side::A => "a",
                    Side::B => "b",
                };
                writeln!(f, "{}, only in {side}", call.name())?;
                write!(f, "  {side}: {}", call.rest())
            }
            Kind::Inputs { a, b } => {
                f.write_str("order of the distinct input images")?;
                for (side, images) in [("a", a), ("b", b)] {
                    write!(f, "\n  {side}:")?;
                    if images.is_empty() {
                        f.write_str(" none")?;
                    }
                    images
                        .iter()
                        .try_for_each(|image| write!(f, " {}", Hex(image)))?;
                }
                Ok(())
            }
        }
    }
}

impl Display for Comparison {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.differences
            .iter()
            .try_for_each(|difference| writeln!(f, "{difference}"))?;
        writeln!(f, "{} difference(s)", self.differences.len())?;
        if self.coarse {
            writeln!(
                f,
                "The exchanges are compared coarsely: per ring position only the order of its \
                 distinct input images. In which exchange an image came, the output images and \
                 the exchanges' answers are not compared."
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_realtime::{Identity, MailboxError};

    fn read(position: u16, index: u16, answer: u8) -> Record {
        Record {
            position: Some(position),
            call: Call::SdoRead {
                index,
                sub: 0,
                result: Ok(vec![answer]),
            },
        }
    }

    fn identity(position: u16, name: &str) -> Record {
        let identity = Identity {
            name: name.into(),
            vendor: 2,
            product: 3,
            revision: 4,
        };
        Record {
            position: Some(position),
            call: Call::Identity(identity),
        }
    }

    fn inputs(position: u16, images: &[u8]) -> Vec<Record> {
        let record = |image: &u8| Record {
            position: Some(position),
            call: Call::Inputs(vec![*image]),
        };
        images.iter().map(record).collect()
    }

    fn trace(records: impl IntoIterator<Item = Record>) -> Trace {
        Trace {
            records: records.into_iter().collect(),
        }
    }

    #[test]
    fn a_call_only_one_recording_has_is_the_only_difference_and_the_calls_after_it_still_pair() {
        let common = [
            identity(1, "drive"),
            read(1, 0x1000, 1),
            read(1, 0x1018, 2),
            read(2, 0x1000, 3),
        ];
        let extra = Record {
            position: Some(1),
            call: Call::SdoWrite {
                index: 0x1a00,
                sub: 7,
                data: vec![9],
                result: Err(MailboxError::Abort(0x0602_0000)),
            },
        };
        let mut longer = common.to_vec();
        longer.insert(2, extra.clone());
        let (shorter, longer) = (trace(common), trace(longer));

        let only = |side| {
            vec![Difference {
                position: Some(1),
                device: Some("drive".into()),
                kind: Kind::Only {
                    side,
                    call: extra.call.clone(),
                },
            }]
        };
        assert_eq!(compare(&longer, &shorter).differences, only(Side::A));
        assert_eq!(compare(&shorter, &longer).differences, only(Side::B));
    }

    #[test]
    fn the_same_calls_in_another_order_are_a_difference() {
        let a = trace([read(1, 0x1000, 1), read(1, 0x1018, 2)]);
        let b = trace([read(1, 0x1018, 2), read(1, 0x1000, 1)]);
        assert!(!compare(&a, &b).differences.is_empty());
    }

    #[test]
    fn a_device_is_named_as_each_recording_s_discovery_names_it() {
        let a = trace([identity(1, "iX7NH"), read(1, 0x1000, 1)]);
        let b = trace([identity(1, "iX7NH-G"), read(1, 0x1000, 2)]);
        let differences = compare(&a, &b).differences;
        assert_eq!(differences.len(), 2);
        for difference in differences {
            let device = difference.device.expect("the discovery names the device");
            assert!(
                device.contains("iX7NH") && device.contains("iX7NH-G"),
                "{device}"
            );
        }
    }

    #[test]
    fn exchanges_differ_only_when_a_position_s_distinct_input_images_come_in_another_order() {
        let exchange = || Record {
            position: None,
            call: Call::Exchange(Ok(())),
        };
        let recorded = |position_3: &[u8]| {
            let mut records = vec![exchange()];
            records.extend(inputs(3, position_3));
            records.extend(inputs(4, &[7, 7]));
            trace(records)
        };
        let a = recorded(&[0, 0, 1, 1, 1, 2]);

        // The same images, each held for another number of exchanges.
        let later = compare(&a, &recorded(&[0, 1, 1, 2, 2, 2, 2]));
        assert_eq!(later.differences, []);
        assert!(later.coarse);

        let reordered = compare(&a, &recorded(&[0, 2, 1]));
        assert_eq!(
            reordered.differences,
            [Difference {
                position: Some(3),
                device: None,
                kind: Kind::Inputs {
                    a: vec![vec![0], vec![1], vec![2]],
                    b: vec![vec![0], vec![2], vec![1]],
                },
            }]
        );
    }

    #[test]
    fn a_comparison_without_exchanges_is_not_coarse() {
        let a = trace([read(1, 0x1000, 1)]);
        assert!(!compare(&a, &a).coarse);
    }
}
