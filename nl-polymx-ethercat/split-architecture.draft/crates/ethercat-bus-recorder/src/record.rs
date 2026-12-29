//! What a recording holds, and its text: one record per line,
//! `<ring position or -> <call> [<data written>] -> <answer>`, numbers and bytes in hex.

use ethercat_realtime::{BusError, ExchangeError, Identity, MailboxError};
use std::fmt::{self, Display, Formatter, Write};
use std::str::FromStr;

/// One call to the bus with its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The ring position the call names. `None` for a call to the whole ring.
    pub position: Option<u16>,
    pub call: Call,
}

/// A change of the ring's state during the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    MapProcessData,
    SafeOp,
    Op,
}

const STEPS: [(Step, &str); 3] = [
    (Step::MapProcessData, "map-process-data"),
    (Step::SafeOp, "safe-op"),
    (Step::Op, "op"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Discover(Result<(), BusError>),
    /// One device of a discovery, at its ring position.
    Identity(Identity),
    SdoRead {
        index: u16,
        sub: u8,
        result: Result<Vec<u8>, MailboxError>,
    },
    /// A read through the bus's mailbox, off the cycle thread.
    MailboxSdoRead {
        index: u16,
        sub: u8,
        result: Result<Vec<u8>, MailboxError>,
    },
    SdoWrite {
        index: u16,
        sub: u8,
        data: Vec<u8>,
        result: Result<(), MailboxError>,
    },
    RegisterWrite {
        address: u16,
        data: Vec<u8>,
        result: Result<(), BusError>,
    },
    Step {
        step: Step,
        result: Result<(), BusError>,
    },
    /// The recorder ended the start at this step; the bus was not called.
    Refused(Step),
    ImageSizes {
        inputs: usize,
        outputs: usize,
    },
    Exchange(Result<(), ExchangeError>),
    /// The output image staged for the exchange that follows.
    Outputs(Vec<u8>),
    /// The input image read after the exchange before it.
    Inputs(Vec<u8>),
}

impl Call {
    /// The call without what was written and answered: its kind and, where it has one, the
    /// object or register it names. Two records of the same position with the same name are
    /// the same call.
    pub fn name(&self) -> String {
        match self {
            Call::Discover(_) => "discover".into(),
            Call::Identity(_) => "identity".into(),
            Call::SdoRead { index, sub, .. } => format!("sdo-read {index:#06x}:{sub:02x}"),
            Call::MailboxSdoRead { index, sub, .. } => {
                format!("mailbox-sdo-read {index:#06x}:{sub:02x}")
            }
            Call::SdoWrite { index, sub, .. } => format!("sdo-write {index:#06x}:{sub:02x}"),
            Call::RegisterWrite { address, .. } => format!("register-write {address:#06x}"),
            Call::Step { step, .. } | Call::Refused(step) => step.name().into(),
            Call::ImageSizes { .. } => "image-sizes".into(),
            Call::Exchange(_) => "exchange".into(),
            Call::Outputs(_) => "outputs".into(),
            Call::Inputs(_) => "inputs".into(),
        }
    }

    /// What follows the name on the record's line: the data written, if any, and the answer.
    pub fn rest(&self) -> String {
        let mut rest = String::new();
        self.write_rest(&mut rest).expect("writing to a string");
        rest
    }

    fn write_rest(&self, f: &mut impl Write) -> fmt::Result {
        match self {
            Call::Discover(result) | Call::Step { result, .. } => bus_answer(f, result),
            Call::Identity(identity) => {
                f.write_str("-> name=")?;
                quote(f, &identity.name)?;
                write!(
                    f,
                    " vendor={:#010x} product={:#010x} revision={:#010x}",
                    identity.vendor, identity.product, identity.revision
                )
            }
            Call::SdoRead { result, .. } | Call::MailboxSdoRead { result, .. } => match result {
                Ok(data) => write!(f, "-> ok {}", Hex(data)),
                Err(error) => mailbox_error(f, error),
            },
            Call::SdoWrite { data, result, .. } => {
                write!(f, "{} ", Hex(data))?;
                match result {
                    Ok(()) => f.write_str("-> ok"),
                    Err(error) => mailbox_error(f, error),
                }
            }
            Call::RegisterWrite { data, result, .. } => {
                write!(f, "{} ", Hex(data))?;
                bus_answer(f, result)
            }
            Call::Refused(_) => f.write_str("-> refused"),
            Call::ImageSizes { inputs, outputs } => write!(f, "-> in={inputs} out={outputs}"),
            Call::Exchange(result) => f.write_str(match result {
                Ok(()) => "-> ok",
                Err(ExchangeError::NoResponse) => "-> no-response",
                Err(ExchangeError::Incomplete) => "-> incomplete",
                Err(ExchangeError::Bus) => "-> bus",
            }),
            Call::Outputs(image) | Call::Inputs(image) => write!(f, "-> {}", Hex(image)),
        }
    }
}

impl Step {
    fn name(self) -> &'static str {
        let (_, name) = STEPS
            .iter()
            .find(|(step, _)| *step == self)
            .expect("every step is named");
        name
    }
}

fn bus_answer(f: &mut impl Write, result: &Result<(), BusError>) -> fmt::Result {
    match result {
        Ok(()) => f.write_str("-> ok"),
        Err(BusError(error)) => {
            f.write_str("-> error ")?;
            quote(f, error)
        }
    }
}

fn mailbox_error(f: &mut impl Write, error: &MailboxError) -> fmt::Result {
    match error {
        MailboxError::Full => f.write_str("-> full"),
        MailboxError::Closed => f.write_str("-> closed"),
        MailboxError::NoSuchDevice => f.write_str("-> no-such-device"),
        MailboxError::EepromInterface => f.write_str("-> eeprom-interface"),
        MailboxError::Abort(code) => write!(f, "-> abort {code:#010x}"),
        MailboxError::Bus(error) => {
            f.write_str("-> bus ")?;
            quote(f, error)
        }
    }
}

/// Bytes as hex digits in the order they travel; `-` for none.
pub(crate) struct Hex<'a>(pub &'a [u8]);

impl Display for Hex<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_char('-');
        }
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// A text between double quotes that holds no space-separated token boundary and no line end:
/// `"`, `\` and control characters are escaped.
fn quote(f: &mut impl Write, text: &str) -> fmt::Result {
    f.write_char('"')?;
    for character in text.chars() {
        match character {
            '"' | '\\' => write!(f, "\\{character}")?,
            control if control.is_control() => write!(f, "\\u{{{:x}}}", u32::from(control))?,
            plain => f.write_char(plain)?,
        }
    }
    f.write_char('"')
}

impl Display for Record {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.position {
            Some(position) => write!(f, "{position} ")?,
            None => f.write_str("- ")?,
        }
        write!(f, "{} ", self.call.name())?;
        self.call.write_rest(f)
    }
}

/// Splits a line at the spaces outside double quotes.
fn tokens(line: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let (mut start, mut quoted, mut escaped) = (0, false, false);
    for (at, character) in line.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                tokens.push(&line[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    tokens.push(&line[start..]);
    tokens
}

fn unquote(token: &str) -> Result<String, String> {
    let malformed = || format!("{token} is not a quoted text");
    let inner = token
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .ok_or_else(malformed)?;
    let mut text = String::new();
    let mut rest = inner;
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        if character != '\\' {
            text.push(character);
            continue;
        }
        if let Some(code) = rest.strip_prefix("u{") {
            let (code, after) = code.split_once('}').ok_or_else(malformed)?;
            let code = u32::from_str_radix(code, 16).map_err(|_| malformed())?;
            text.push(char::from_u32(code).ok_or_else(malformed)?);
            rest = after;
        } else {
            let escaped = rest.chars().next().ok_or_else(malformed)?;
            text.push(escaped);
            rest = &rest[escaped.len_utf8()..];
        }
    }
    Ok(text)
}

fn bytes(token: &str) -> Result<Vec<u8>, String> {
    if token == "-" {
        return Ok(Vec::new());
    }
    let malformed = || format!("{token} is not bytes in hex");
    if !token.is_ascii() || token.len() % 2 != 0 {
        return Err(malformed());
    }
    (0..token.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&token[at..at + 2], 16).map_err(|_| malformed()))
        .collect()
}

/// A number written as `0x` and hex digits.
fn hex<T: TryFrom<u32>>(token: &str) -> Result<T, String> {
    token
        .strip_prefix("0x")
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .and_then(|number| T::try_from(number).ok())
        .ok_or_else(|| format!("{token} is not a hex number that fits"))
}

/// The value of `label=value`.
fn labelled<'a>(token: &'a str, label: &str) -> Result<&'a str, String> {
    token
        .strip_prefix(label)
        .and_then(|rest| rest.strip_prefix('='))
        .ok_or_else(|| format!("{token} is not {label}=..."))
}

/// An object as `index:subindex`.
fn object(token: &str) -> Result<(u16, u8), String> {
    let malformed = || format!("{token} is not an object's index:subindex");
    let (index, sub) = token.split_once(':').ok_or_else(malformed)?;
    let sub = u8::from_str_radix(sub, 16).map_err(|_| malformed())?;
    Ok((hex(index)?, sub))
}

fn parse_bus_answer(answer: &[&str]) -> Result<Result<(), BusError>, String> {
    match answer {
        ["ok"] => Ok(Ok(())),
        ["error", error] => Ok(Err(BusError(unquote(error)?))),
        _ => Err("not an answer of the bus".into()),
    }
}

/// A mailbox answer whose success is read by `ok` from what follows `ok`.
fn parse_mailbox_answer<T>(
    answer: &[&str],
    ok: impl FnOnce(&[&str]) -> Result<T, String>,
) -> Result<Result<T, MailboxError>, String> {
    Ok(Err(match answer {
        ["ok", data @ ..] => return ok(data).map(Ok),
        ["full"] => MailboxError::Full,
        ["closed"] => MailboxError::Closed,
        ["no-such-device"] => MailboxError::NoSuchDevice,
        ["eeprom-interface"] => MailboxError::EepromInterface,
        ["abort", code] => MailboxError::Abort(hex(code)?),
        ["bus", error] => MailboxError::Bus(unquote(error)?),
        _ => return Err("not an answer of the mailbox".into()),
    }))
}

fn parse_read(answer: &[&str]) -> Result<Result<Vec<u8>, MailboxError>, String> {
    parse_mailbox_answer(answer, |data| match data {
        [data] => bytes(data),
        _ => Err("a read answers with one run of bytes".into()),
    })
}

impl FromStr for Record {
    type Err = String;

    fn from_str(line: &str) -> Result<Record, String> {
        let tokens = tokens(line);
        let arrow = tokens.iter().position(|token| *token == "->");
        let arrow = arrow.ok_or("no -> between the call and its answer")?;
        let (asked, answer) = (&tokens[..arrow], &tokens[arrow + 1..]);
        let [position, name, arguments @ ..] = asked else {
            return Err("no ring position and call".into());
        };
        let position = match *position {
            "-" => None,
            position => Some(
                position
                    .parse()
                    .map_err(|_| format!("{position} is not a ring position"))?,
            ),
        };
        let number = |token: &str| {
            token
                .parse::<usize>()
                .map_err(|_| format!("{token} is not a number of bytes"))
        };
        let call = match (*name, arguments, answer) {
            ("discover", [], answer) => Call::Discover(parse_bus_answer(answer)?),
            ("identity", [], [name, vendor, product, revision]) => Call::Identity(Identity {
                name: unquote(labelled(name, "name")?)?,
                vendor: hex(labelled(vendor, "vendor")?)?,
                product: hex(labelled(product, "product")?)?,
                revision: hex(labelled(revision, "revision")?)?,
            }),
            ("sdo-read", [read], answer) => {
                let (index, sub) = object(read)?;
                let result = parse_read(answer)?;
                Call::SdoRead { index, sub, result }
            }
            ("mailbox-sdo-read", [read], answer) => {
                let (index, sub) = object(read)?;
                let result = parse_read(answer)?;
                Call::MailboxSdoRead { index, sub, result }
            }
            ("sdo-write", [written, data], answer) => {
                let (index, sub) = object(written)?;
                let result = parse_mailbox_answer(answer, |rest| match rest {
                    [] => Ok(()),
                    _ => Err("a write answers with nothing after ok".into()),
                })?;
                Call::SdoWrite {
                    index,
                    sub,
                    data: bytes(data)?,
                    result,
                }
            }
            ("register-write", [address, data], answer) => Call::RegisterWrite {
                address: hex(address)?,
                data: bytes(data)?,
                result: parse_bus_answer(answer)?,
            },
            ("image-sizes", [], [inputs, outputs]) => Call::ImageSizes {
                inputs: number(labelled(inputs, "in")?)?,
                outputs: number(labelled(outputs, "out")?)?,
            },
            ("exchange", [], [answer]) => Call::Exchange(match *answer {
                "ok" => Ok(()),
                "no-response" => Err(ExchangeError::NoResponse),
                "incomplete" => Err(ExchangeError::Incomplete),
                "bus" => Err(ExchangeError::Bus),
                other => return Err(format!("{other} is not an answer of an exchange")),
            }),
            ("outputs", [], [image]) => Call::Outputs(bytes(image)?),
            ("inputs", [], [image]) => Call::Inputs(bytes(image)?),
            (name, [], answer) => {
                let step = STEPS.iter().find(|(_, text)| *text == name);
                let (step, _) = *step.ok_or_else(|| format!("{name}: no such call"))?;
                match answer {
                    ["refused"] => Call::Refused(step),
                    answer => Call::Step {
                        step,
                        result: parse_bus_answer(answer)?,
                    },
                }
            }
            (name, ..) => return Err(format!("{name}: no such call with these arguments")),
        };
        Ok(Record { position, call })
    }
}

/// A recording: every record in the order of the calls. Its text has one record per line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Trace {
    pub records: Vec<Record>,
}

impl Trace {
    /// What the device at `position` called itself in the discovery.
    pub fn device(&self, position: u16) -> Option<&str> {
        self.records.iter().find_map(|record| match &record.call {
            Call::Identity(identity) if record.position == Some(position) => {
                Some(identity.name.as_str())
            }
            _ => None,
        })
    }

    /// Whether the recorder ended the start that was recorded.
    pub fn refused(&self) -> bool {
        self.records
            .iter()
            .any(|record| matches!(record.call, Call::Refused(_)))
    }

    /// How many exchanges were recorded.
    pub fn exchanges(&self) -> usize {
        let exchange = |record: &&Record| matches!(record.call, Call::Exchange(_));
        self.records.iter().filter(exchange).count()
    }
}

impl Display for Trace {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.records
            .iter()
            .try_for_each(|record| writeln!(f, "{record}"))
    }
}

/// The line of a recording's text that is not a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Counted from 1.
    pub line: usize,
    pub problem: String,
}

impl Display for ParseError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.problem)
    }
}

impl std::error::Error for ParseError {}

impl FromStr for Trace {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Trace, ParseError> {
        let records = text.lines().enumerate().map(|(number, line)| {
            line.parse().map_err(|problem| ParseError {
                line: number + 1,
                problem,
            })
        });
        Ok(Trace {
            records: records.collect::<Result<_, _>>()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(position: Option<u16>, call: Call) -> Record {
        Record { position, call }
    }

    #[test]
    fn every_kind_of_record_and_answer_reads_back_from_its_text_as_it_was() {
        let bus_error = || BusError("no \"link\" \\ on\nenp3s0 ".into());
        let read_answers = [
            Ok(vec![0x02, 0x00, 0xff]),
            Ok(Vec::new()),
            Err(MailboxError::Full),
            Err(MailboxError::Closed),
            Err(MailboxError::NoSuchDevice),
            Err(MailboxError::EepromInterface),
            Err(MailboxError::Abort(0x0602_0000)),
            Err(MailboxError::Bus("timeout -> ok \u{7f}é".into())),
        ];
        let mut records = vec![
            record(None, Call::Discover(Ok(()))),
            record(None, Call::Discover(Err(bus_error()))),
            record(
                Some(0),
                Call::Identity(Identity {
                    name: "EL1008 8K. Dig. \"Eingang\" 24V, 3ms".into(),
                    vendor: 2,
                    product: 0x03f0_3052,
                    revision: u32::MAX,
                }),
            ),
            record(
                Some(3),
                Call::ImageSizes {
                    inputs: 19,
                    outputs: 0,
                },
            ),
            record(None, Call::Exchange(Ok(()))),
            record(None, Call::Exchange(Err(ExchangeError::NoResponse))),
            record(None, Call::Exchange(Err(ExchangeError::Incomplete))),
            record(None, Call::Exchange(Err(ExchangeError::Bus))),
            record(Some(65535), Call::Outputs(vec![0x0f])),
            record(Some(1), Call::Inputs(Vec::new())),
        ];
        for result in read_answers {
            let (index, sub) = (0x1c12, 0x0a);
            let written = result.clone().map(drop);
            records.extend([
                record(
                    Some(7),
                    Call::SdoRead {
                        index,
                        sub,
                        result: result.clone(),
                    },
                ),
                record(Some(7), Call::MailboxSdoRead { index, sub, result }),
                record(
                    Some(7),
                    Call::SdoWrite {
                        index,
                        sub,
                        data: vec![1, 2],
                        result: written,
                    },
                ),
            ]);
        }
        for result in [Ok(()), Err(bus_error())] {
            records.push(record(
                Some(12),
                Call::RegisterWrite {
                    address: 0x0816,
                    data: vec![1],
                    result: result.clone(),
                },
            ));
            for (step, _) in STEPS {
                records.push(record(
                    None,
                    Call::Step {
                        step,
                        result: result.clone(),
                    },
                ));
                records.push(record(None, Call::Refused(step)));
            }
        }
        let trace = Trace { records };

        let text = trace.to_string();
        assert_eq!(text.lines().count(), trace.records.len());
        assert_eq!(text.parse::<Trace>(), Ok(trace));
    }

    #[test]
    fn text_that_is_not_a_record_is_refused_with_the_number_of_its_line() {
        let good = record(Some(1), Call::Inputs(vec![0xff])).to_string();
        for bad in [
            "",
            "1 inputs ff",
            "1 inputs -> f",
            "1 inputs -> zz",
            "x inputs -> ff",
            "1 sdo-read 1c12:00 -> ok 00",
            "1 sdo-read 0x1c12 -> ok 00",
            "1 sdo-read 0x1c12:00 -> perhaps",
            "1 sdo-write 0x1c12:00 00 -> ok 00",
            "- discover -> error unquoted",
            "- discover -> error \"open",
            "- warm-up -> ok",
            "0 identity -> name=\"x\" vendor=0x1 product=0x1",
            "1 image-sizes -> in=1 out=0x100000000",
        ] {
            let text = format!("{good}\n{bad}\n{good}\n");
            let error = text.parse::<Trace>().expect_err(bad);
            assert_eq!(error.line, 2, "{bad}");
        }
    }
}
