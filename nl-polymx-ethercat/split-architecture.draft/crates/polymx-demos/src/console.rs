//! What a demonstration uses in place of a front end: it takes the port, sends every typed line
//! `<signal> on|off` as a command and prints the outcomes and the changes of the signals a
//! demonstration watches, each with its cycle. A line `sdo <position> <index> <subindex>` reads
//! an object of a device through the port's mailbox and prints the reply.
//!
//! On the simulated ring a line that names a wired input sets that input's level instead, in
//! place of the field wiring.

use crate::{simulated_ring, wiring};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_machine_file::Machine;
use ethercat_port::{
    bus_target, State,
    Command, CommandId, Commands, Description, Event, Origin, Outcome, Port, Reason, SdoReply,
    TargetId, TargetKind, Value,
};
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, SimBus, SimHandle, start};
use std::collections::HashMap;
use std::error::Error;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// What every demonstration's command line starts with.
pub const USAGE: &str = "<machine file> (--sim | --interface <name>) [--priority <1-99>]";

/// Cycles the demonstration keeps running after it was asked to end, for its last commands.
const CLOSING_CYCLES: u32 = 20;

/// What may be typed.
const LINES: &str = "type `<signal> on|off`, `sdo <position> <index> <subindex>`, or `quit`";

pub enum Ring {
    Simulated,
    Interface(String),
}

/// A demonstration's command line.
pub struct Arguments {
    pub machine: PathBuf,
    pub ring: Ring,
    /// `SCHED_FIFO` priority of the cycle thread and the TX/RX thread, with all memory locked.
    pub priority: Option<i32>,
    /// The demonstration's own options, each a number.
    numbers: HashMap<String, u64>,
}

impl Arguments {
    /// Reads the process's arguments. `own` names the options of the demonstration itself, each
    /// of which takes a number.
    pub fn parse(own: &[&str]) -> Result<Arguments, String> {
        Arguments::read(std::env::args().skip(1), own)
    }

    pub fn read(
        arguments: impl IntoIterator<Item = String>,
        own: &[&str],
    ) -> Result<Arguments, String> {
        let (mut machine, mut ring, mut priority) = (None, None, None);
        let mut numbers = HashMap::new();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            let mut value = || {
                let value = arguments.next();
                value.ok_or_else(|| format!("{argument} needs a value"))
            };
            let number = |value: String| {
                let number = value.parse::<u64>();
                number.map_err(|_| format!("{argument} needs a number, not {value}"))
            };
            match argument.as_str() {
                "--sim" => ring = Some(Ring::Simulated),
                "--interface" => ring = Some(Ring::Interface(value()?)),
                "--priority" => priority = Some(number(value()?)? as i32),
                option if own.contains(&option) => {
                    numbers.insert(argument.clone(), number(value()?)?);
                }
                option if option.starts_with("--") => return Err(format!("unknown option {option}")),
                _ if machine.is_none() => machine = Some(PathBuf::from(&argument)),
                _ => return Err(format!("unexpected argument {argument}")),
            }
        }
        Ok(Arguments {
            machine: machine.ok_or("no machine file given")?,
            ring: ring.ok_or("give --sim or --interface <name>")?,
            priority,
            numbers,
        })
    }

    /// The number given for one of the demonstration's own options.
    pub fn number(&self, option: &str) -> Option<u64> {
        self.numbers.get(option).copied()
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
fn end_on_signals() {
    extern "C" fn stop(_signal: libc::c_int) {
        STOP.store(true, Ordering::Relaxed);
    }
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGINT, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
    }
}

#[cfg(not(unix))]
fn end_on_signals() {}

#[cfg(feature = "ethercrab")]
fn start_on_interface(
    interface: &str,
    config: Config,
    realtime: RealtimeConfig,
) -> Result<(Port, CycleThread), Box<dyn Error>> {
    let bus = ethercat_realtime::EthercrabBus::open(interface, realtime.priority)?;
    Ok(start(config, bus, realtime)?)
}

#[cfg(not(feature = "ethercrab"))]
fn start_on_interface(
    _interface: &str,
    _config: Config,
    _realtime: RealtimeConfig,
) -> Result<(Port, CycleThread), Box<dyn Error>> {
    Err("built without the `ethercrab` feature: only --sim is available".into())
}

/// Starts the machine on the ring the arguments name and prints it as the port describes it. A
/// ring that is not the machine's is an error. The handle is that of a simulated ring.
pub fn start_machine(
    arguments: &Arguments,
    machine: &Machine,
    config: Config,
) -> Result<(Port, CycleThread, Option<SimHandle>), Box<dyn Error>> {
    // Fails only where the process has a log already, which then takes the lines.
    let _ = tracing_subscriber::fmt().with_writer(std::io::stderr).try_init();
    let realtime = RealtimeConfig {
        priority: arguments.priority,
        lock_memory: arguments.priority.is_some(),
        ..RealtimeConfig::default()
    };
    let (port, cycle, sim) = match &arguments.ring {
        Ring::Simulated => {
            let (bus, sim) = SimBus::with_ring(simulated_ring(machine), config.period());
            let (port, cycle) = start(config, bus, realtime)?;
            (port, cycle, Some(sim))
        }
        Ring::Interface(interface) => {
            let (port, cycle) = start_on_interface(interface, config, realtime)?;
            (port, cycle, None)
        }
    };
    describe(&port.description);
    if !port.description.ring_mismatches.is_empty() {
        cycle.stop();
        cycle.join();
        let mismatches = port.description.ring_mismatches.join("; ");
        return Err(format!("the ring is not the machine's: {mismatches}").into());
    }
    Ok((port, cycle, sim))
}

/// Starts the machine on the ring the arguments name and serves the console until `quit` is
/// typed or the process is asked to end. Changes of the `watch` signals are printed. The
/// `closing` commands are sent before the cycle stops.
pub fn run(
    arguments: &Arguments,
    machine: &Machine,
    config: Config,
    watch: &[&str],
    closing: &[(&str, bool)],
) -> Result<(), Box<dyn Error>> {
    let (port, cycle, sim) = start_machine(arguments, machine, config)?;
    let Port {
        description,
        commands,
        mut updates,
        mailbox,
    } = port;
    println!("{LINES}");

    end_on_signals();
    let (typed, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if typed.send(line).is_err() {
                break;
            }
        }
    });

    let name = |target: TargetId| description.targets[usize::from(target)].name.as_str();
    let watched: Vec<TargetId> = watch
        .iter()
        .filter_map(|name| description.target(name))
        .collect();
    let mut sender = Sender {
        commands,
        sent: HashMap::new(),
        next_id: 0,
    };
    // The cycle of the last change printed, to show how many cycles lie between two of them.
    let mut last_change: Option<u64> = None;
    // Counts down once the demonstration was asked to end.
    let mut closing_left = None;
    // The SDO reads that have no reply yet: as typed, where the reply comes, and the cycle that
    // sent it.
    let mut reads: Vec<(String, Receiver<SdoReply>, u64)> = Vec::new();
    let mut last = None;
    let mut timing = Timing::default();
    let count = |state: &State, of: &str| match description.target(of) {
        Some(target) => state.readings[usize::from(target)].value.number().unwrap_or(0),
        None => 0,
    };
    // The state has the longest of the last second; this is the longest of the run.
    let mut functions_longest = 0.0_f64;
    let functions = description.target(bus_target::FUNCTIONS_LONGEST);
    while let Some(update) = updates.wait() {
        timing.cycle(update.state.period, update.state.at);
        if let Some(functions) = functions
            && let Value::Decimal(Some(longest)) = update.state.readings[usize::from(functions)].value
        {
            functions_longest = functions_longest.max(longest);
        }
        for event in update.events {
            match event {
                Event::Outcome {
                    id,
                    outcome,
                    period,
                    ..
                } => {
                    let text = sender.sent.remove(&id).unwrap_or_default();
                    println!("cycle {period}: {text}: {}", told(&description, outcome));
                }
                Event::Changed {
                    target,
                    value,
                    period,
                    ..
                } if watched.contains(&target) => {
                    let since = last_change.map_or(String::new(), |last| {
                        format!(" (+{})", period - last)
                    });
                    println!("cycle {period}{since}: {} = {}", name(target), shown(value));
                    last_change = Some(period);
                }
                _ => {}
            }
        }
        if update.events_lost > 0 {
            println!("{} change events were lost", update.events_lost);
        }
        let period = update.state.period;
        reads.retain(|(text, reply, sent)| {
            let answer = match reply.try_recv() {
                Ok(Ok(bytes)) => read_bytes(&bytes),
                Ok(Err(error)) => error.to_string(),
                Err(TryRecvError::Disconnected) => "the mailbox thread ended".to_owned(),
                Err(TryRecvError::Empty) => return true,
            };
            println!("cycle {period}: {text}: {answer} ({} cycles after it was sent)", period - sent);
            false
        });
        last = Some((
            update.state.period,
            count(update.state, bus_target::FAILED_EXCHANGES),
            count(update.state, bus_target::OVERRUNS),
        ));

        match &mut closing_left {
            Some(0) => break,
            Some(left) => *left -= 1,
            None => {
                let mut quit = STOP.load(Ordering::Relaxed);
                for line in lines.try_iter() {
                    let text = line.trim();
                    match typed_line(text, &description) {
                        Typed::Quit => quit = true,
                        Typed::Nothing => {}
                        Typed::Unknown(problem) => println!("{problem}"),
                        Typed::Sdo(position, index, sub) => {
                            match mailbox.sdo_read(position, index, sub) {
                                Ok(reply) => reads.push((text.to_owned(), reply, period)),
                                Err(refused) => println!("{text}: {refused}"),
                            }
                        }
                        Typed::Level(target, level) => {
                            let field = sim.as_ref().filter(|_| wired_input(&description, target));
                            match (field, wiring(machine, name(target))) {
                                (Some(sim), Some((position, channel))) => {
                                    set_field_input(sim, position, channel, level);
                                    println!("simulated wiring: {text}");
                                }
                                _ => sender.send(text, target, level),
                            }
                        }
                    }
                }
                if quit {
                    for (signal, level) in closing {
                        let text = format!("{signal} {}", shown(Value::Digital(*level)));
                        match description.target(signal) {
                            Some(target) => sender.send(&text, target, *level),
                            None => println!("no signal {signal}"),
                        }
                    }
                    closing_left = Some(CLOSING_CYCLES);
                }
            }
        }
    }

    cycle.stop();
    cycle.join();
    if let Some((period, failed_exchanges, overruns)) = last {
        println!(
            "{period} cycles; {failed_exchanges} failed exchanges; {overruns} cycles overrun; the cycle functions took at most {functions_longest} us"
        );
    }
    if let Some(mean) = timing.mean() {
        println!(
            "a cycle started every {mean:?} on average; of the {} pairs of cycles in a row the console saw, the longest lay {:?} apart",
            timing.in_a_row, timing.longest
        );
    }
    Ok(())
}

/// When the cycles started, from the states the console saw. It does not see every cycle.
#[derive(Default)]
struct Timing {
    first: Option<(u64, Instant)>,
    last: Option<(u64, Instant)>,
    /// Pairs of cycles seen one right after the other.
    in_a_row: u64,
    /// The longest time between the starts of such a pair.
    longest: Duration,
}

impl Timing {
    fn cycle(&mut self, period: u64, at: Instant) {
        if let Some((before, started)) = self.last
            && period == before + 1
        {
            self.in_a_row += 1;
            self.longest = self.longest.max(at.duration_since(started));
        }
        self.first.get_or_insert((period, at));
        self.last = Some((period, at));
    }

    /// The time from one cycle's start to the next, over everything seen.
    fn mean(&self) -> Option<Duration> {
        let ((first, started), (last, ended)) = (self.first?, self.last?);
        let cycles = u32::try_from(last.checked_sub(first)?).ok().filter(|cycles| *cycles > 0)?;
        Some(ended.duration_since(started) / cycles)
    }
}

/// Sends commands and keeps each as it was typed until its outcome comes.
struct Sender {
    commands: Commands,
    sent: HashMap<CommandId, String>,
    next_id: CommandId,
}

impl Sender {
    fn send(&mut self, text: &str, target: TargetId, level: bool) {
        self.next_id += 1;
        let command = Command {
            id: self.next_id,
            target,
            value: Value::Digital(level),
        };
        match self.commands.submit(command) {
            Ok(()) => drop(self.sent.insert(self.next_id, text.to_owned())),
            Err(full) => println!("{text}: {full}"),
        }
    }
}

/// Whether the target is an input a terminal reads, which only the field wiring sets.
fn wired_input(description: &Description, target: TargetId) -> bool {
    let target = &description.targets[usize::from(target)];
    target.kind == TargetKind::Digital && !target.writable && target.origin == Origin::Wired
}

fn set_field_input(sim: &SimHandle, position: u16, channel: u8, level: bool) {
    sim.with_device::<SimTerminal, _>(position, |terminal| terminal.set_input(channel, level));
}

/// The machine as the port describes it.
fn describe(description: &Description) {
    println!(
        "machine {}, period {:?}",
        description.machine, description.period
    );
    for target in &description.targets {
        let place = match target.device {
            Some(position) => format!("ring position {position}"),
            None => "virtual".to_owned(),
        };
        let access = if target.writable { "written" } else { "read" };
        println!("  {:<20} {:<12} {access:<8} {place}", target.name, target.kind.name());
    }
    for function in &description.functions {
        println!("  function block {}", function.name);
    }
}

enum Typed {
    Level(TargetId, bool),
    /// An SDO read: ring position, index, subindex.
    Sdo(u16, u16, u8),
    Quit,
    Nothing,
    Unknown(String),
}

fn typed_line(line: &str, description: &Description) -> Typed {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words[..] {
        [] => Typed::Nothing,
        ["quit" | "q"] => Typed::Quit,
        ["sdo", position, index, sub] => match sdo(position, index, sub) {
            Some((position, index, sub)) => Typed::Sdo(position, index, sub),
            None => Typed::Unknown("an SDO read needs three numbers that fit".to_owned()),
        },
        [signal, level] => {
            let level = match level {
                "on" | "1" | "true" => true,
                "off" | "0" | "false" => false,
                other => return Typed::Unknown(format!("`{other}` is neither on nor off")),
            };
            match description.target(signal) {
                Some(target) => Typed::Level(target, level),
                None => Typed::Unknown(format!("no signal {signal}")),
            }
        }
        _ => Typed::Unknown(LINES.to_owned()),
    }
}

/// The ring position, index and subindex of an SDO read, from the three words typed.
fn sdo(position: &str, index: &str, sub: &str) -> Option<(u16, u16, u8)> {
    Some((number(position)?, number(index)?, number(sub)?))
}

/// A typed number, decimal or with `0x` in hexadecimal. `None` when it is none or does not fit.
fn number<N: TryFrom<u64>>(text: &str) -> Option<N> {
    let number = match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => text.parse(),
    };
    N::try_from(number.ok()?).ok()
}

/// An SDO reply's bytes, as they came.
fn read_bytes(bytes: &[u8]) -> String {
    let hex: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{} bytes: {}", bytes.len(), hex.join(" "))
}

fn shown(value: Value) -> String {
    match value {
        Value::Digital(true) => "on".to_owned(),
        Value::Digital(false) => "off".to_owned(),
        other => format!("{other:?}"),
    }
}

/// A command's outcome in words, a function block by its name.
fn told(description: &Description, outcome: Outcome) -> String {
    let function = |id| description.functions[usize::from(id)].name.as_str();
    match outcome {
        Outcome::Applied => "applied".to_owned(),
        Outcome::Rejected(Reason::Refused { function: by, why }) => {
            format!("refused by {}: {why}", function(by))
        }
        Outcome::Rejected(reason) => format!("rejected: {reason:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::sdo;

    #[test]
    fn an_sdo_read_s_numbers_are_decimal_or_hexadecimal() {
        assert_eq!(sdo("3", "0x1018", "2"), Some((3, 0x1018, 2)));
        assert_eq!(sdo("0x0a", "4120", "0x01"), Some((10, 4120, 1)));
    }

    #[test]
    fn an_sdo_read_with_a_number_that_does_not_fit_is_none() {
        assert_eq!(sdo("3", "0x10000", "2"), None, "the index has 16 bits");
        assert_eq!(sdo("3", "0x1018", "256"), None, "the subindex has 8 bits");
        assert_eq!(sdo("x", "0x1018", "2"), None);
    }
}
