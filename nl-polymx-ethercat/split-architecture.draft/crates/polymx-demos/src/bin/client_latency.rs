//! The client latency test: how long after a client sends a command it sees what the command
//! did, over gRPC and the running cycle. It is a client of a running server, and commands one
//! digital target while it follows another: the signals of the `repeater` demonstration, or an
//! output, whose outcome comes once the terminal received the level.
//!
//! It sends `--rounds` commands, prints the times and ends.

use clap::{Args, Parser};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::{self, value};
use ethercat_grpc::{VERSION_KEY, version};
use ethercat_port::bus_target;
use polymx_demos::{RETURNED, SENT};
use std::error::Error;
use std::time::{Duration, Instant};
use tonic::Request;
use tonic::transport::Channel;

/// How long the client waits for a command's outcome and effect.
const ANSWERED_WITHIN: Duration = Duration::from_secs(5);

#[derive(Parser)]
struct Arguments {
    /// The server's address.
    #[arg(long, default_value = "http://127.0.0.1:50051")]
    address: String,
    #[command(flatten)]
    signals: Signals,
    /// How many commands to send.
    #[arg(long, default_value_t = 2000, value_parser = clap::value_parser!(u64).range(1..))]
    rounds: u64,
}

/// What the client commands and where it sees the effect. An output reads as the level the next
/// exchange carries.
#[derive(Clone, Args)]
struct Signals {
    #[arg(long, default_value = SENT)]
    commanded: String,
    #[arg(long, default_value = RETURNED)]
    followed: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let Arguments { address, signals, rounds } = Arguments::parse();
    let mut client = MachineClient::connect(address).await?;
    print_measured(&signals, &give_commands(&mut client, &signals, rounds).await?);
    Ok(())
}

/// What the client saw while it commanded one signal.
struct Measured {
    rounds: Vec<Round>,
    bus: BusFigures,
}

/// What the client saw of one command.
struct Round {
    /// How long a read took just before it.
    read: Duration,
    /// From sending the command to its outcome, and to the change of the followed signal.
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

async fn give_commands(
    client: &mut MachineClient<Channel>,
    signals: &Signals,
    rounds: u64,
) -> Result<Measured, Box<dyn Error>> {
    let machine = client.describe(proto::DescribeRequest::default()).await?.into_inner();
    let period = Duration::from_micros(machine.period_us);
    let followed = signals.followed.clone();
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
        let command = command(&signals.commanded, level)?;
        let sent = Instant::now();
        let answers = async {
            tokio::join!(async { (client.command(command).await, sent.elapsed()) }, async {
                (follow.message().await, sent.elapsed())
            },)
        };
        let ((answer, outcome), (told, effect)) = tokio::time::timeout(ANSWERED_WITHIN, answers).await?;
        let answered = applied_in(answer?.into_inner())?;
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

/// Where in the cycle a round's command is sent, from 0 to 1. Steps of the golden ratio fill
/// the cycle evenly for any number of rounds.
fn place_in_cycle(round: u64) -> f64 {
    (round as f64 * 0.618_033_988_749_895).fract()
}

/// The command that sets `target`, from a client of this server's own version.
fn command(target: &str, level: bool) -> Result<Request<proto::Commands>, Box<dyn Error>> {
    let value = proto::Value { is: Some(value::Is::Boolean(level)) };
    let command = proto::TargetValue { target: target.to_owned(), value: Some(value) };
    let mut request = Request::new(proto::Commands { commands: vec![command] });
    request.metadata_mut().insert(VERSION_KEY, version::current().parse()?);
    Ok(request)
}

/// The cycle that gave the outcome of an applied command; an error where it was not applied.
fn applied_in(outcome: proto::Outcome) -> Result<u64, String> {
    match outcome {
        proto::Outcome { period: Some(period), rejection: None } => Ok(period),
        other => Err(format!("the command was not applied: {other:?}")),
    }
}

fn value(told: &proto::Told) -> Option<&value::Is> {
    told.reading.as_ref()?.value.as_ref()?.is.as_ref()
}

fn digital(told: &proto::Told) -> Result<bool, String> {
    match value(told) {
        Some(value::Is::Boolean(level)) => Ok(*level),
        other => Err(format!("{} is not on or off: {other:?}", told.target)),
    }
}

fn number(told: &proto::Told) -> Result<i64, String> {
    match value(told) {
        Some(value::Is::Integer(number)) => Ok(*number),
        other => Err(format!("{} is not an integer: {other:?}", told.target)),
    }
}

/// A measured time; 0 while the cycle has none yet.
fn microseconds(told: &proto::Told) -> Result<f64, String> {
    match value(told) {
        Some(value::Is::Float(measured)) => Ok(measured.value.unwrap_or(0.0)),
        other => Err(format!("{} is not a measurement: {other:?}", told.target)),
    }
}

fn print_measured(signals: &Signals, measured: &Measured) {
    let Measured { rounds, bus } = measured;
    println!("{} commands to {}, seen on {}, in ms:", rounds.len(), signals.commanded, signals.followed);
    print_times("a read, asked to answered", rounds.iter().map(|round| round.read));
    print_times("a command, sent to outcome", rounds.iter().map(|round| round.outcome));
    print_times("a command, sent to its effect seen", rounds.iter().map(|round| round.effect));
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
mod tests {
    use super::*;
    use ethercat_frontend::ClientLimits;
    use ethercat_grpc::{ExtraServices, ServiceOptions, serve};
    use ethercat_machine_file::Machine;
    use ethercat_realtime::{RealtimeConfig, SimBus, start};
    use polymx_demos::{families, repeater, simulated_ring};
    use std::net::TcpListener;

    #[tokio::test(flavor = "multi_thread")]
    async fn a_virtual_signal_s_outcome_comes_from_the_cycle_of_its_effect() {
        let measured = measured_on_the_simulated_bench(SENT, RETURNED).await;
        assert!(measured.rounds.iter().all(|round| round.outcome_later == 0));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_output_s_outcome_comes_from_the_cycle_after_the_one_that_set_it() {
        let measured = measured_on_the_simulated_bench("BenchOutput", "BenchOutput").await;
        assert!(measured.rounds.iter().all(|round| round.outcome_later == 1));
    }

    /// Commands `commanded` on the bench's simulated ring; every command has a round.
    async fn measured_on_the_simulated_bench(commanded: &str, followed: &str) -> Measured {
        const ROUNDS: u64 = 20;
        let machine = Machine::parse(include_str!("../../config/bench.toml")).unwrap();
        let mut config = machine.config(&families());
        repeater(&mut config);
        let (bus, _sim) = SimBus::with_ring(simulated_ring(&machine), config.period());
        let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
        let clients = ethercat_frontend::start(port, Vec::new(), ClientLimits::default()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (options, services) = (ServiceOptions::default(), ExtraServices::default());
        tokio::spawn(serve(clients, options, services, listener, std::future::pending()));
        let mut client = MachineClient::connect(address).await.unwrap();
        let signals = Signals { commanded: commanded.into(), followed: followed.into() };
        let measured = give_commands(&mut client, &signals, ROUNDS).await;
        cycle.stop();
        cycle.join();
        let measured = measured.unwrap();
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
