//! The client latency test: how long after a client gives a command it sees what the command
//! did, over gRPC and the running cycle. A function block repeats the signal `Sent` in the
//! signal `Returned` where a wire would lead from an output to an input. Both are virtual, so it
//! runs on a ring without a single terminal.
//!
//! Where the machine file has an output named `BenchOutput`, the client then commands that one
//! too. Its outcome comes once the terminal received the level.
//!
//! The server and the client are both in this process and speak over TCP on this computer. The
//! client gives `--rounds` commands, prints the times and ends.

use ethercat_frontend::{ClientLimits, Clients};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{self, outcome, outcomes, value};
use ethercat_grpc::{ExtraServices, ServiceOptions, VERSION_KEY, serve, version};
use ethercat_port::bus_target;
use ethercat_machine_file::Machine;
use ethercat_realtime::Config;
use polymx_demos::console::{Arguments, USAGE, start_machine};
use polymx_demos::families;
use std::error::Error;
use std::net::TcpListener;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use tonic::Request;
use tonic::transport::Channel;

/// The function block's name.
const REPEATER: &str = "Repeater";
/// The client-writable signal.
const SENT: &str = "Sent";
/// The signal that repeats [`SENT`]. Only the function block sets it.
const RETURNED: &str = "Returned";
/// The output of a terminal that is commanded too, where the machine file has it.
const OUTPUT: &str = "BenchOutput";
/// Commands the client gives each signal, where the command line gives no number.
const ROUNDS: u64 = 2000;
/// How long the client waits for a command's outcome and effect.
const ANSWERED_WITHIN: Duration = Duration::from_secs(5);

/// Adds the repeater to the machine.
fn repeater(config: &mut Config) {
    let sent = config.virtual_signal(SENT, false).client_writable();
    let returned = config.virtual_signal(RETURNED, false).read_only();
    config.on_cycle(REPEATER, move |io| {
        let level = io.read(sent);
        io.set(returned, level);
    });
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}\nusage: client_latency {USAGE} [--rounds <number>]");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse(&["--rounds"])?;
    let rounds = arguments.number("--rounds").unwrap_or(ROUNDS);
    if rounds == 0 {
        return Err("--rounds must be above 0".into());
    }
    let machine = Machine::load(&arguments.machine)?;
    let mut config = machine.config(&families());
    repeater(&mut config);
    let period = config.period();
    let mut signals = vec![THROUGH_THE_FUNCTION_BLOCK];
    if machine.signals.iter().any(|signal| signal.name == OUTPUT) {
        signals.push(TO_THE_OUTPUT);
    }
    let (port, cycle, _) = start_machine(&arguments, &machine, config)?;
    let measured = ethercat_frontend::start(port, Vec::new(), ClientLimits::default())
        .map_err(Box::from)
        .and_then(|clients| measure(clients, period, rounds, &signals));
    cycle.stop();
    cycle.join();
    for (signals, measured) in signals.iter().zip(measured?) {
        print_measured(signals, &measured);
    }
    Ok(())
}

/// What the client commands and where it sees the effect.
#[derive(Clone, Copy)]
struct Signals {
    commanded: &'static str,
    followed: &'static str,
}

const THROUGH_THE_FUNCTION_BLOCK: Signals = Signals { commanded: SENT, followed: RETURNED };
/// An output reads as the level the next exchange carries.
const TO_THE_OUTPUT: Signals = Signals { commanded: OUTPUT, followed: OUTPUT };

/// What the client saw while it commanded one signal.
struct Measured {
    rounds: Vec<Round>,
    bus: BusFigures,
}

/// What the client saw of one command.
struct Round {
    /// How long a read took just before it.
    read: Duration,
    /// From giving the command to its outcome, and to the change of the followed signal.
    outcome: Duration,
    effect: Duration,
    /// Cycles from the one that changed the followed signal to the one that gave the outcome.
    outcome_later: i64,
}

/// The cycle's own figures over the rounds, from the machine's `bus.` targets.
#[derive(Default)]
struct BusFigures {
    failed_exchanges: i64,
    overruns: i64,
    /// In microseconds, each the longest of the values read: they cover the last second.
    wake_late: f64,
    exchange: f64,
    cycle: f64,
}

/// Serves the machine on a free port of this computer and measures from a client of it, each of
/// `signals` in turn. The
/// client has a thread and a runtime of its own, as a client in another process would.
fn measure(
    clients: Clients,
    period: Duration,
    rounds: u64,
    signals: &[Signals],
) -> Result<Vec<Measured>, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}", listener.local_addr()?);
    let server = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    server.spawn(serve(clients, ServiceOptions::default(), ExtraServices::default(), listener, std::future::pending()));
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let measured = client.block_on(async {
        let mut client = MachineClient::connect(address).await?;
        let mut measured = Vec::new();
        for signals in signals {
            measured.push(give_commands(&mut client, *signals, period, rounds).await?);
        }
        Ok(measured)
    });
    // The client's connection ends before the server's threads do.
    drop(client);
    server.shutdown_background();
    measured
}

async fn give_commands(
    client: &mut MachineClient<Channel>,
    signals: Signals,
    period: Duration,
    rounds: u64,
) -> Result<Measured, Box<dyn Error>> {
    let followed = signals.followed.to_owned();
    let follow = proto::FollowRequest { targets: vec![followed.clone()], at_most_every_ms: 0 };
    let mut follow = client.follow(follow).await?.into_inner();
    let first = follow.message().await?.ok_or("the server ended the follow call")?;
    let mut level = digital(&first)?;

    let mut bus = BusFigures::default();
    let (failed_before, overruns_before) = bus.read(client).await?;
    let mut times = Vec::new();
    for round in 0..rounds {
        // The last answer came right after a cycle. The wait spreads the commands evenly over
        // the cycle. The thread sleeps, because tokio's timer counts in whole milliseconds.
        std::thread::sleep(period + period.mul_f64(place_in_cycle(round)));
        let asked = Instant::now();
        client.read(proto::TargetNames { targets: vec![followed.clone()] }).await?;
        let read = asked.elapsed();

        std::thread::sleep(period.mul_f64(place_in_cycle(round)));
        level = !level;
        let command = command(signals.commanded, level)?;
        let given = Instant::now();
        let answers = async {
            tokio::join!(
                async { (client.command(command).await, given.elapsed()) },
                async { (follow.message().await, given.elapsed()) },
            )
        };
        let ((outcomes, outcome), (told, effect)) =
            tokio::time::timeout(ANSWERED_WITHIN, answers).await?;
        let answered = applied_in(outcomes?.into_inner())?;
        let told = told?.ok_or("the server ended the follow call")?;
        if digital(&told)? != level {
            return Err(format!("{followed} changed to the level before the command").into());
        }
        let outcome_later = answered.cast_signed() - told.period.cast_signed();
        times.push(Round { read, outcome, effect, outcome_later });
        let (failed, overruns) = bus.read(client).await?;
        bus.failed_exchanges = failed - failed_before;
        bus.overruns = overruns - overruns_before;
    }
    Ok(Measured { rounds: times, bus })
}

impl BusFigures {
    /// Reads the figures: keeps the longest times and returns the counts since the machine's
    /// start, of failed exchanges and of overruns.
    async fn read(&mut self, client: &mut MachineClient<Channel>) -> Result<(i64, i64), Box<dyn Error>> {
        use bus_target::{CYCLE_LONGEST, EXCHANGE_LONGEST, FAILED_EXCHANGES, OVERRUNS, WAKE_LATE_LONGEST};
        let targets = [FAILED_EXCHANGES, OVERRUNS, WAKE_LATE_LONGEST, EXCHANGE_LONGEST, CYCLE_LONGEST];
        let targets = targets.map(str::to_owned).to_vec();
        let told = client.read(proto::TargetNames { targets }).await?.into_inner().readings;
        let [failed, overruns, wake_late, exchange, cycle] = told.as_slice() else {
            return Err("the server did not answer every figure asked".into());
        };
        self.wake_late = self.wake_late.max(microseconds(wake_late)?);
        self.exchange = self.exchange.max(microseconds(exchange)?);
        self.cycle = self.cycle.max(microseconds(cycle)?);
        Ok((number(failed)?, number(overruns)?))
    }
}

/// Where in the cycle a round's command is given, from 0 to 1. Steps of the golden ratio fill
/// the cycle evenly for any number of rounds.
fn place_in_cycle(round: u64) -> f64 {
    (round as f64 * 0.618_033_988_749_895).fract()
}

/// The command that sets `target`, from a client of this server's own version.
fn command(target: &str, level: bool) -> Result<Request<proto::Commands>, Box<dyn Error>> {
    let value = proto::Value { is: Some(value::Is::Digital(level)) };
    let command = proto::TargetValue { target: target.to_owned(), value: Some(value) };
    let mut request = Request::new(proto::Commands { commands: vec![command] });
    request.metadata_mut().insert(VERSION_KEY, version::current().parse()?);
    Ok(request)
}

/// The cycle that gave the outcome of an applied command; an error where it was not applied.
fn applied_in(outcomes: proto::Outcomes) -> Result<u64, String> {
    match outcomes.is {
        Some(outcomes::Is::Outcome(proto::Outcome { is: Some(outcome::Is::Applied(_)) })) => {
            Ok(outcomes.period)
        }
        other => Err(format!("the command was not applied: {other:?}")),
    }
}

fn value(told: &proto::Told) -> Option<&value::Is> {
    told.reading.as_ref()?.value.as_ref()?.is.as_ref()
}

fn digital(told: &proto::Told) -> Result<bool, String> {
    match value(told) {
        Some(value::Is::Digital(level)) => Ok(*level),
        other => Err(format!("{} is not on or off: {other:?}", told.target)),
    }
}

fn number(told: &proto::Told) -> Result<i64, String> {
    match value(told) {
        Some(value::Is::Number(number)) => Ok(i64::from(*number)),
        other => Err(format!("{} is not a number: {other:?}", told.target)),
    }
}

/// A measured time; 0 while the cycle has none yet.
fn microseconds(told: &proto::Told) -> Result<f64, String> {
    match value(told) {
        Some(value::Is::Measurement(measured)) => Ok(measured.value.unwrap_or(0.0)),
        other => Err(format!("{} is not a measurement: {other:?}", told.target)),
    }
}

fn print_measured(signals: &Signals, measured: &Measured) {
    let Measured { rounds, bus } = measured;
    println!("{} commands to {}, seen on {}, in ms:", rounds.len(), signals.commanded, signals.followed);
    print_times("a read, asked to answered", rounds.iter().map(|round| round.read));
    print_times("a command, given to outcome", rounds.iter().map(|round| round.outcome));
    print_times("a command, given to its effect seen", rounds.iter().map(|round| round.effect));
    let later = || rounds.iter().map(|round| round.outcome_later);
    println!(
        "  the outcome came {} to {} cycles after the effect",
        later().min().unwrap_or(0),
        later().max().unwrap_or(0)
    );
    println!(
        "  bus: {} failed exchanges, {} overruns; longest: started late {:.0} µs, exchange {:.0} µs, cycle {:.0} µs",
        bus.failed_exchanges, bus.overruns, bus.wake_late, bus.exchange, bus.cycle
    );
}

fn print_times(what: &str, times: impl Iterator<Item = Duration>) {
    let mut times: Vec<Duration> = times.collect();
    times.sort();
    let mean = times.iter().sum::<Duration>().as_secs_f64() / times.len() as f64;
    let ms = |time: Duration| time.as_secs_f64() * 1e3;
    println!(
        "  {what:<36} least {:.3}  median {:.3}  mean {:.3}  99% {:.3}  most {:.3}",
        ms(times[0]),
        ms(share(&times, 0.5)),
        mean * 1e3,
        ms(share(&times, 0.99)),
        ms(times[times.len() - 1]),
    );
}

/// The time that `part` of the sorted times do not exceed.
fn share(sorted: &[Duration], part: f64) -> Duration {
    let count = (sorted.len() as f64 * part).ceil() as usize;
    sorted[count.clamp(1, sorted.len()) - 1]
}

#[cfg(test)]
#[path = "../testing.rs"]
mod testing;

#[cfg(test)]
mod tests {
    use super::testing::{is_on, machine, rig};
    use super::*;
    use ethercat_port::{Outcome, Value};
    use ethercat_realtime::{RealtimeConfig, SimBus, start};
    use polymx_demos::simulated_ring;

    const MACHINE: &str = include_str!("../../config/bench.toml");

    #[test]
    fn the_repeater_follows_in_the_cycle_that_applies_the_command() {
        let mut rig = rig(MACHINE, repeater);
        rig.step();
        for level in [true, false] {
            assert_eq!(rig.command(SENT, Value::Digital(level)), Some(Outcome::Applied));
            assert_eq!(is_on(&rig, RETURNED), level);
        }
    }

    #[test]
    fn a_virtual_signal_s_outcome_comes_from_the_cycle_of_its_effect() {
        let measured = measured_on_the_simulated_bench(THROUGH_THE_FUNCTION_BLOCK);
        assert!(measured.rounds.iter().all(|round| round.outcome_later == 0));
    }

    #[test]
    fn an_output_s_outcome_comes_from_the_cycle_after_the_one_that_set_it() {
        let measured = measured_on_the_simulated_bench(TO_THE_OUTPUT);
        assert!(measured.rounds.iter().all(|round| round.outcome_later == 1));
    }

    /// Commands `signals` on the bench's simulated ring; every command has a round.
    fn measured_on_the_simulated_bench(signals: Signals) -> Measured {
        const ROUNDS: u64 = 20;
        let machine = machine(MACHINE);
        let mut config = machine.config(&families());
        repeater(&mut config);
        let period = config.period();
        let (bus, _sim) = SimBus::with_ring(simulated_ring(&machine), period);
        let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
        let clients = ethercat_frontend::start(port, Vec::new(), ClientLimits::default()).unwrap();
        let measured = measure(clients, period, ROUNDS, &[signals]);
        cycle.stop();
        cycle.join();
        let measured = measured.unwrap().remove(0);
        assert_eq!(measured.rounds.len() as u64, ROUNDS);
        measured
    }

    #[test]
    fn a_share_of_the_times_is_the_time_that_many_do_not_exceed() {
        let times: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(share(&times, 0.5), Duration::from_millis(50));
        assert_eq!(share(&times, 0.99), Duration::from_millis(99));
        assert_eq!(share(&times[..1], 0.5), Duration::from_millis(1));
    }
}
