//! The client latency test: how long after a client gives a command it sees what the command
//! did, over gRPC and the running cycle. A function block repeats the signal `Sent` in the
//! signal `Returned` where a wire would lead from an output to an input. Both are virtual, so it
//! runs on a ring without a single terminal, such as the bench of `config/bench.toml`.
//!
//! The server and the client are both in this process and speak over TCP on this computer. The
//! client gives `--rounds` commands, prints the times and ends.

use ethercat_frontend::{ClientLimits, Clients};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{self, outcome, outcomes, value};
use ethercat_grpc::{ServiceOptions, VERSION_KEY, serve, version};
use ethercat_machine_file::Machine;
use ethercat_realtime::Config;
use polymx_demos::console::{Arguments, USAGE, start_machine};
use polymx_demos::families;
use std::error::Error;
use std::net::TcpListener;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use tonic::Request;

/// The function block's name.
const REPEATER: &str = "Repeater";
/// The client-writable signal.
const SENT: &str = "Sent";
/// The signal that repeats [`SENT`]. Only the function block sets it.
const RETURNED: &str = "Returned";
/// Commands the client gives, where the command line gives no number.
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
    let (port, cycle, _) = start_machine(&arguments, &machine, config)?;
    let measured = ethercat_frontend::start(port, Vec::new(), ClientLimits::default())
        .map_err(Box::from)
        .and_then(|clients| measure(clients, period, rounds));
    cycle.stop();
    cycle.join();
    let times = measured?;
    println!("{rounds} rounds, in ms:");
    print_times("a read, asked to answered", times.iter().map(|round| round.read));
    print_times("a command, given to outcome", times.iter().map(|round| round.outcome));
    print_times("a command, given to its effect seen", times.iter().map(|round| round.effect));
    let later = times.iter().map(|round| round.cycles_later).max();
    println!("the effect came at most {} cycles after the outcome's", later.unwrap_or(0));
    Ok(())
}

/// What the client saw of one command.
struct Round {
    /// How long a read took just before it.
    read: Duration,
    /// From giving the command to its outcome, and to the change of [`RETURNED`].
    outcome: Duration,
    effect: Duration,
    /// Cycles from the one that applied the command to the one that changed [`RETURNED`].
    cycles_later: u64,
}

/// Serves the machine on a free port of this computer and measures from a client of it. The
/// client has a thread and a runtime of its own, as a client in another process would.
fn measure(clients: Clients, period: Duration, rounds: u64) -> Result<Vec<Round>, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = format!("http://{}", listener.local_addr()?);
    let server = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    server.spawn(serve(clients, ServiceOptions::default(), listener, std::future::pending()));
    let client = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let measured = client.block_on(give_commands(address, period, rounds));
    // The client's connection ends before the server's threads do.
    drop(client);
    server.shutdown_background();
    measured
}

async fn give_commands(
    address: String,
    period: Duration,
    rounds: u64,
) -> Result<Vec<Round>, Box<dyn Error>> {
    let mut client = MachineClient::connect(address).await?;
    let follow = proto::FollowRequest { targets: vec![RETURNED.to_owned()], at_most_every_ms: 0 };
    let mut follow = client.follow(follow).await?.into_inner();
    let first = follow.message().await?.ok_or("the server ended the follow call")?;
    let mut level = digital(&first)?;

    let mut times = Vec::new();
    for round in 0..rounds {
        // The last answer came right after a cycle. The wait spreads the commands evenly over
        // the cycle. The thread sleeps, because tokio's timer counts in whole milliseconds.
        std::thread::sleep(period + period.mul_f64(place_in_cycle(round)));
        let asked = Instant::now();
        client.read(proto::TargetNames { targets: vec![RETURNED.to_owned()] }).await?;
        let read = asked.elapsed();

        std::thread::sleep(period.mul_f64(place_in_cycle(round)));
        level = !level;
        let command = command(level)?;
        let given = Instant::now();
        let answers = async {
            tokio::join!(
                async { (client.command(command).await, given.elapsed()) },
                async { (follow.message().await, given.elapsed()) },
            )
        };
        let ((outcomes, outcome), (told, effect)) =
            tokio::time::timeout(ANSWERED_WITHIN, answers).await?;
        let applied = applied_in(outcomes?.into_inner())?;
        let told = told?.ok_or("the server ended the follow call")?;
        if digital(&told)? != level {
            return Err(format!("{RETURNED} changed to the level before the command").into());
        }
        let cycles_later = told.period.checked_sub(applied).ok_or("the effect came before the command")?;
        times.push(Round { read, outcome, effect, cycles_later });
    }
    Ok(times)
}

/// Where in the cycle a round's command is given, from 0 to 1. Steps of the golden ratio fill
/// the cycle evenly for any number of rounds.
fn place_in_cycle(round: u64) -> f64 {
    (round as f64 * 0.618_033_988_749_895).fract()
}

/// The command that sets [`SENT`], from a client of this server's own version.
fn command(level: bool) -> Result<Request<proto::Commands>, Box<dyn Error>> {
    let value = proto::Value { is: Some(value::Is::Digital(level)) };
    let command = proto::TargetValue { target: SENT.to_owned(), value: Some(value) };
    let mut request = Request::new(proto::Commands { commands: vec![command] });
    request.metadata_mut().insert(VERSION_KEY, version::current().parse()?);
    Ok(request)
}

/// The cycle that applied a command; an error where none did.
fn applied_in(outcomes: proto::Outcomes) -> Result<u64, String> {
    match outcomes.is {
        Some(outcomes::Is::Outcome(proto::Outcome { is: Some(outcome::Is::Applied(_)) })) => {
            Ok(outcomes.period)
        }
        other => Err(format!("the command was not applied: {other:?}")),
    }
}

fn digital(told: &proto::Told) -> Result<bool, String> {
    let value = told.reading.as_ref().and_then(|reading| reading.value.as_ref());
    match value.and_then(|value| value.is.as_ref()) {
        Some(value::Is::Digital(level)) => Ok(*level),
        other => Err(format!("{} is not on or off: {other:?}", told.target)),
    }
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
    fn a_client_sees_the_effect_of_every_command_it_gives() {
        const ROUNDS: u64 = 20;
        let machine = machine(MACHINE);
        let mut config = machine.config(&families());
        repeater(&mut config);
        let period = config.period();
        let (bus, _sim) = SimBus::with_ring(simulated_ring(&machine), period);
        let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
        let clients = ethercat_frontend::start(port, Vec::new(), ClientLimits::default()).unwrap();
        let rounds = measure(clients, period, ROUNDS);
        cycle.stop();
        cycle.join();
        let rounds = rounds.unwrap();
        assert_eq!(rounds.len() as u64, ROUNDS);
        assert!(rounds.iter().all(|round| round.cycles_later == 0));
    }

    #[test]
    fn a_share_of_the_times_is_the_time_that_many_do_not_exceed() {
        let times: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(share(&times, 0.5), Duration::from_millis(50));
        assert_eq!(share(&times, 0.99), Duration::from_millis(99));
        assert_eq!(share(&times[..1], 0.5), Duration::from_millis(1));
    }
}
