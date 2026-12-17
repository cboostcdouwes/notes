//! One output of the ring wired back to one input. See README.md.

mod echo;
mod stats;

use async_io::block_on;
use echo::{Echo, Outcome, Tracker};
use ethercrab::error::Error;
use ethercrab::std::ethercat_now;
use ethercrab::{MainDevice, MainDeviceConfig, PduStorage, SubDeviceGroup, Timeouts};
use stats::Samples;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MAX_SUBDEVICES: usize = 16;
const MAX_FRAMES: usize = 16;
const MAX_PDU_DATA: usize = PduStorage::element_size(1100);
static PDU_STORAGE: PduStorage<MAX_FRAMES, MAX_PDU_DATA> = PduStorage::new();

/// Bytes of process data of the two looped terminals together, at most.
const LOOPED_PDI: usize = 16;
/// What one exchange's working counter reads when the input terminal was read (1) and the
/// output terminal written (2).
const WORKING_COUNTER: u16 = 3;
/// Failed exchanges in a row that end the run.
const FAILED_IN_A_ROW: u32 = 100;
/// Exchanges with the output low before the two terminals are taken out of OP.
const CLOSING_EXCHANGES: u32 = 5;

/// The two looped terminals go operational. Every other device stays in PRE-OP, where it
/// exchanges no process data and its outputs stay off.
#[derive(Default)]
struct Groups {
    looped: SubDeviceGroup<2, LOOPED_PDI>,
    untouched: SubDeviceGroup<MAX_SUBDEVICES, 1>,
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_signal: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// A channel of a terminal, both counted from 0 as the machine file counts them.
#[derive(Clone, Copy)]
struct Channel {
    index: usize,
    channel: usize,
}

struct Args {
    interface: String,
    output: Channel,
    input: Channel,
    period: Duration,
    edges: u32,
    hold: u32,
    timeout: u32,
    priority: Option<i32>,
}

const USAGE: &str = "usage: ring-loopback <interface> --out <ring index>:<channel> \
--in <ring index>:<channel> --period-us <n> --edges <n> [--hold <periods>] \
[--timeout <periods>] [--priority <SCHED_FIFO priority>]
Ring indexes and channels count from 0.";

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    fn channel(text: &str) -> Result<Channel, String> {
        let (index, channel) = text
            .split_once(':')
            .ok_or_else(|| format!("{text}: expected <ring index>:<channel>"))?;
        Ok(Channel {
            index: number(index)?,
            channel: number(channel)?,
        })
    }
    fn number<T: std::str::FromStr>(text: &str) -> Result<T, String> {
        text.parse().map_err(|_| format!("{text}: not a number"))
    }

    let interface = args.next().ok_or("no interface")?;
    let (mut output, mut input, mut period, mut edges) = (None, None, None, None);
    let (mut hold, mut timeout, mut priority) = (5, None, None);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| format!("{flag}: no value"))?;
        match flag.as_str() {
            "--out" => output = Some(channel(&value)?),
            "--in" => input = Some(channel(&value)?),
            "--period-us" => period = Some(Duration::from_micros(number(&value)?)),
            "--edges" => edges = Some(number(&value)?),
            "--hold" => hold = number(&value)?,
            "--timeout" => timeout = Some(number(&value)?),
            "--priority" => priority = Some(number(&value)?),
            _ => return Err(format!("{flag}: unknown")),
        }
    }
    let output = output.ok_or("no --out")?;
    let input = input.ok_or("no --in")?;
    let period = period.ok_or("no --period-us")?;
    if period.is_zero() {
        return Err("--period-us is 0".into());
    }
    if output.index == input.index {
        return Err("--out and --in name the same terminal".into());
    }
    Ok(Args {
        interface,
        output,
        input,
        period,
        edges: edges.ok_or("no --edges")?,
        hold,
        // One second without the level coming back.
        timeout: timeout.unwrap_or((1_000_000 / period.as_micros().max(1)).max(1) as u32),
        priority,
    })
}

/// `SCHED_FIFO` and locked memory for this thread and the threads it starts.
fn realtime(priority: i32) -> Result<(), String> {
    // SAFETY: plain libc calls on the calling thread; the parameter outlives the call.
    unsafe {
        if libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) != 0 {
            return Err(format!("mlockall: {}", std::io::Error::last_os_error()));
        }
        // The structure has more fields on some C libraries.
        let mut param: libc::sched_param = std::mem::zeroed();
        param.sched_priority = priority;
        // Not `sched_setscheduler`: musl has it as a stub that answers ENOSYS.
        let error = libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &param);
        if error != 0 {
            return Err(format!(
                "SCHED_FIFO priority {priority}: {}",
                std::io::Error::from_raw_os_error(error)
            ));
        }
    }
    Ok(())
}

struct Direction {
    by_periods: BTreeMap<u32, u32>,
    at_least: Samples,
    at_most: Samples,
}

impl Direction {
    fn new(edges: usize) -> Direction {
        Direction {
            by_periods: BTreeMap::new(),
            at_least: Samples::with_capacity(edges),
            at_most: Samples::with_capacity(edges),
        }
    }

    fn add(&mut self, echo: &Echo) {
        *self.by_periods.entry(echo.periods).or_default() += 1;
        self.at_least.push(echo.at_least);
        self.at_most.push(echo.at_most);
    }
}

fn micros(duration: Duration) -> String {
    format!("{:.1}", duration.as_secs_f64() * 1e6)
}

fn print_samples(label: &str, samples: &mut Samples) {
    match samples.summary() {
        Some(s) => println!(
            "{label}: n {}  min {}  median {}  p99 {}  p99.9 {}  max {}  (µs)",
            s.count,
            micros(s.min),
            micros(s.median),
            micros(s.p99),
            micros(s.p999),
            micros(s.max)
        ),
        None => println!("{label}: no samples"),
    }
}

fn print_direction(label: &str, direction: &mut Direction) {
    let periods: Vec<String> = direction
        .by_periods
        .iter()
        .map(|(periods, count)| format!("{periods} periods: {count}"))
        .collect();
    println!("{label} edges, read back after: {}", periods.join(", "));
    print_samples(
        &format!("{label} latency at least"),
        &mut direction.at_least,
    );
    print_samples(&format!("{label} latency at most"), &mut direction.at_most);
}

fn run(args: &Args) -> Result<(), String> {
    if let Some(priority) = args.priority {
        realtime(priority)?;
    }
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGINT, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
    }

    let (tx, rx, pdu_loop) = PDU_STORAGE.try_split().map_err(|_| "PDU storage in use")?;
    let main = MainDevice::new(
        pdu_loop,
        Timeouts {
            wait_loop_delay: Duration::from_millis(2),
            mailbox_response: Duration::from_millis(1000),
            ..Default::default()
        },
        MainDeviceConfig::default(),
    );
    let interface = args.interface.clone();
    std::thread::Builder::new()
        .name("ethercat-txrx".into())
        .spawn(move || {
            if let Err(error) = ethercrab::std::tx_rx_task_io_uring(&interface, tx, rx) {
                eprintln!("TX/RX on {interface} ended: {error}");
                STOP.store(true, Ordering::Relaxed);
            }
        })
        .map_err(|error| format!("spawning the TX/RX thread: {error}"))?;

    let names = RefCell::new(Vec::new());
    let groups = block_on(main.init::<MAX_SUBDEVICES, _>(
        ethercat_now,
        Groups::default(),
        |groups: &Groups, device| {
            let mut names = names.borrow_mut();
            let index = names.len();
            names.push(device.name().to_owned());
            if index == args.output.index || index == args.input.index {
                Ok(&groups.looped)
            } else {
                Ok(&groups.untouched)
            }
        },
    ))
    .map_err(|error| format!("starting the ring: {error}"))?;
    let names = names.into_inner();
    for (index, name) in names.iter().enumerate() {
        let role = if index == args.output.index {
            "output, goes to OP"
        } else if index == args.input.index {
            "input, goes to OP"
        } else {
            "stays in PRE-OP"
        };
        println!("{index:2}  {name:<40} {role}");
    }
    // A wrong index would switch some other terminal's output: stop before OP.
    let named = |channel: Channel, family: &str| match names.get(channel.index) {
        Some(name) if name.starts_with(family) => Ok(()),
        Some(name) => Err(format!(
            "ring index {} is {name}, not {family}*",
            channel.index
        )),
        None => Err(format!("no ring index {}", channel.index)),
    };
    named(args.output, "EL2")?;
    named(args.input, "EL1")?;

    let Groups { looped, untouched } = groups;
    let looped = block_on(async {
        let looped = looped.into_safe_op(&main).await?;
        // Feeds the SyncManager watchdogs before the switch to OP.
        looped.tx_rx(&main).await?;
        looped.into_op(&main).await
    })
    .map_err(|error: Error| format!("going operational: {error}"))?;

    // Within the group the two keep their ring order.
    let (output_at, input_at) = if args.output.index < args.input.index {
        (0, 1)
    } else {
        (1, 0)
    };
    let output = looped
        .subdevice(&main, output_at)
        .map_err(|error| error.to_string())?;
    let input = looped
        .subdevice(&main, input_at)
        .map_err(|error| error.to_string())?;
    let (out_byte, out_bit) = (args.output.channel / 8, args.output.channel % 8);
    let (in_byte, in_bit) = (args.input.channel / 8, args.input.channel % 8);
    if output.outputs_raw().len() <= out_byte {
        return Err(format!(
            "the output terminal has {} output bytes",
            output.outputs_raw().len()
        ));
    }
    if input.inputs_raw().len() <= in_byte {
        return Err(format!(
            "the input terminal has {} input bytes",
            input.inputs_raw().len()
        ));
    }

    let mut tracker = Tracker::new(args.hold, args.timeout);
    let edges = args.edges as usize;
    let periods_expected = edges.saturating_mul(args.hold as usize + 8);
    let mut lateness = Samples::with_capacity(periods_expected);
    let mut exchange = Samples::with_capacity(periods_expected);
    let mut rising = Direction::new(edges);
    let mut falling = Direction::new(edges);
    let (mut measured, mut discarded, mut failed, mut failed_in_a_row) = (0u32, 0u32, 0u32, 0u32);
    let (mut overruns, mut periods) = (0u64, 0u64);
    let mut result = Ok(());

    let started = Instant::now();
    let mut deadline = started + args.period;
    while measured < args.edges && !STOP.load(Ordering::Relaxed) {
        let now = Instant::now();
        if let Some(early) = deadline.checked_duration_since(now) {
            std::thread::sleep(early);
        }
        let woke = Instant::now();
        lateness.push(woke.saturating_duration_since(deadline));
        deadline += args.period;
        // A period that is already over is skipped, not caught up.
        while deadline <= woke {
            deadline += args.period;
            overruns += 1;
        }
        periods += 1;

        let mut image = output.outputs_raw_mut();
        image.fill(0);
        image[out_byte] = u8::from(tracker.level()) << out_bit;
        drop(image);

        let sent = Instant::now();
        let response = block_on(looped.tx_rx(&main));
        let received = Instant::now();
        exchange.push(received - sent);

        let seen = match response {
            Ok(response) if response.all_op() && response.working_counter == WORKING_COUNTER => {
                failed_in_a_row = 0;
                Some(input.inputs_raw()[in_byte] >> in_bit & 1 == 1)
            }
            _ => {
                failed += 1;
                failed_in_a_row += 1;
                None
            }
        };
        if failed_in_a_row >= FAILED_IN_A_ROW {
            result = Err(format!("{FAILED_IN_A_ROW} exchanges failed in a row"));
            break;
        }
        match tracker.exchanged(sent, received, seen) {
            Ok(Outcome::Echo(echo)) => {
                measured += 1;
                if echo.rising {
                    rising.add(&echo);
                } else {
                    falling.add(&echo);
                }
            }
            Ok(Outcome::Discarded) => discarded += 1,
            Ok(Outcome::Synced | Outcome::Nothing) => {}
            Err(none) => {
                result = Err(format!(
                    "the output at {} was not read back at the input within {} periods",
                    if none.level { "high" } else { "low" },
                    none.periods
                ));
                break;
            }
        }
    }
    let ran = started.elapsed();

    output.outputs_raw_mut().fill(0);
    for _ in 0..CLOSING_EXCHANGES {
        std::thread::sleep(args.period);
        let _ = block_on(looped.tx_rx(&main));
    }
    let closed = block_on(async {
        looped
            .into_safe_op(&main)
            .await?
            .into_pre_op(&main)
            .await
            .map(drop)
    });
    if let Err(error) = closed {
        eprintln!("leaving OP: {error}");
    }
    drop(untouched);

    println!();
    println!(
        "period {} µs, {} periods in {:.1} s, scheduling {}",
        args.period.as_micros(),
        periods,
        ran.as_secs_f64(),
        match args.priority {
            Some(priority) => format!("SCHED_FIFO {priority}, memory locked"),
            None => "default".into(),
        }
    );
    println!(
        "edges measured {measured}, discarded {discarded}; exchanges failed {failed}; periods skipped {overruns}"
    );
    print_samples("wake-up after the deadline", &mut lateness);
    print_samples("exchange, send to receive", &mut exchange);
    print_direction("rising", &mut rising);
    print_direction("falling", &mut falling);
    result
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
