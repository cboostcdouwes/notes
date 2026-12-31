//! The sorter on the demonstrations' machine: an item passes a sensor, and when a client asked
//! for it, a valve opens a fixed number of cycles after the item left and stays open for a fixed
//! number of cycles. The client decides what is ejected, in its own time. The cycle decides
//! when, to the cycle.
//!
//! A client sets `Eject`, then pass something through the sensor: the valve's output opens `--delay`
//! cycles after the item left, for `--blast` cycles.

use clap::{Args, Parser};
use ethercat_port::Value;
use ethercat_realtime::{Config, Refusal, SequenceIo};
use polymx_demos::serve;
use std::error::Error;

/// The function block's name, as a refusal names it.
const SORTER: &str = "Sorter";
/// The client's request to eject the next item. True until that item was ejected.
const EJECT: &str = "Eject";
/// True while an item is in front of the sensor.
const SENSOR: &str = "PalletAtA";
/// The valve's output: the looped one, so `LoopIn` reads back what left the terminal.
const VALVE: &str = "LoopOut";
/// Shows the valve's level to whoever stands at the machine.
const VALVE_LAMP: &str = "Red";

/// In cycles.
#[derive(Debug, Clone, Copy, Args)]
struct Timing {
    /// From the cycle that saw the item gone to the cycle that opens the valve.
    #[arg(long, default_value_t = 500)]
    delay: u32,
    /// How long the valve stays open.
    #[arg(long, default_value_t = 100)]
    blast: u32,
}

/// Adds the sorter to the machine. An item that passes while an earlier one is being ejected
/// is not seen.
fn sorter(config: &mut Config, timing: Timing) {
    let sensor = config.input(SENSOR);
    let valve = config.output(VALVE);
    let lamp = config.output(VALVE_LAMP);
    let request = config.virtual_signal(EJECT, false).client_writable();

    // A second request while one is pending is refused.
    config.on_command(SORTER, move |io, command| {
        let requests = command.target == request.id() && command.value == Value::Boolean(true);
        match requests && io.read(request) {
            true => Err(Refusal("an eject is pending")),
            false => Ok(()),
        }
    });

    config.sequence(SORTER, async move |io: SequenceIo| {
        loop {
            // An item in front of the sensor, then gone. A level that is not known is neither.
            io.until(|io| io.read(sensor) == Some(true)).await;
            io.until(|io| io.read(sensor) == Some(false)).await;
            if !io.read(request) {
                continue;
            }
            io.wait_cycles(timing.delay).await;
            io.set(valve, true);
            io.wait_cycles(timing.blast).await;
            io.set(valve, false);
            io.set(request, false);
        }
    });

    config.on_cycle("ValveLamp", move |io| io.set(lamp, io.read(valve)));
}

#[derive(Parser)]
struct Arguments {
    #[command(flatten)]
    server: ethercat_server::Arguments,
    #[command(flatten)]
    timing: Timing,
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments = Arguments::parse();
    serve(&arguments.server, |config| sorter(config, arguments.timing))
}

#[cfg(test)]
#[path = "../testing.rs"]
mod testing;

#[cfg(test)]
mod tests {
    use super::testing::{is_on, machine, rig};
    use super::*;
    use ethercat_devices_beckhoff::SimTerminal;
    use ethercat_machine_file::Machine;
    use ethercat_port::{Outcome, Reason};
    use ethercat_testkit::Rig;

    const MACHINE: &str = include_str!("../../config/machine.toml");
    const ON: Value = Value::Boolean(true);
    const TIMING: Timing = Timing { delay: 5, blast: 3 };

    fn sorter() -> Rig {
        let mut rig = rig(MACHINE, |config| super::sorter(config, TIMING));
        rig.step();
        rig
    }

    /// The cycle the rig stepped last.
    fn cycle(rig: &Rig) -> u64 {
        rig.state.as_ref().expect("stepped at least once").period
    }

    /// The ring position and channel a signal of the machine file is wired to.
    fn wiring(machine: &Machine, signal: &str) -> Option<(u16, u8)> {
        let signal = machine.signals.iter().find(|entry| entry.name == signal)?;
        let channel = signal.config.get("channel")?.as_integer()?;
        Some((signal.device, u8::try_from(channel).ok()?))
    }

    /// Sets what the field wiring presents to the sensor's input.
    fn set_sensor(rig: &Rig, level: bool) {
        let (position, channel) = wiring(&machine(MACHINE), SENSOR).unwrap();
        rig.sim.with_device::<SimTerminal, _>(position, |terminal| terminal.set_input(channel, level));
    }

    /// Lets an item pass the sensor. Returns the cycle that saw it gone.
    fn pass_an_item(rig: &mut Rig) -> u64 {
        set_sensor(rig, true);
        rig.steps(2);
        set_sensor(rig, false);
        rig.step();
        cycle(rig)
    }

    /// Steps until the valve's output is at `level`. Returns the cycle that set it.
    fn valve_at(rig: &mut Rig, level: bool) -> u64 {
        let limit = (TIMING.delay + TIMING.blast) as usize + 5;
        rig.step_until("the valve changes", limit, |rig| is_on(rig, VALVE) == level);
        cycle(rig)
    }

    #[test]
    fn a_requested_item_opens_the_valve_the_delay_after_it_left_for_the_length_of_the_blast() {
        let mut rig = sorter();
        assert_eq!(rig.command(EJECT, ON), Some(Outcome::Applied));
        let gone = pass_an_item(&mut rig);

        let opened = valve_at(&mut rig, true);
        let closed = valve_at(&mut rig, false);
        assert_eq!(opened - gone, u64::from(TIMING.delay));
        assert_eq!(closed - opened, u64::from(TIMING.blast));
    }

    #[test]
    fn an_item_nobody_requested_leaves_the_valve_closed() {
        let mut rig = sorter();
        pass_an_item(&mut rig);
        rig.steps((TIMING.delay + TIMING.blast) as usize + 5);
        assert_eq!(rig.edges(VALVE).0, 0);
    }

    #[test]
    fn a_request_ends_with_the_blast_of_its_item() {
        let mut rig = sorter();
        rig.command(EJECT, ON);
        pass_an_item(&mut rig);
        valve_at(&mut rig, true);
        assert!(is_on(&rig, EJECT), "pending while the valve is open");
        valve_at(&mut rig, false);
        assert!(!is_on(&rig, EJECT));
    }

    #[test]
    fn a_second_request_while_one_is_pending_is_refused_by_the_sorter() {
        let mut rig = sorter();
        assert_eq!(rig.command(EJECT, ON), Some(Outcome::Applied));
        let sorter = rig.function(SORTER);
        assert!(matches!(
            rig.command(EJECT, ON),
            Some(Outcome::Rejected(Reason::Refused { function, .. })) if function == sorter
        ));
    }

    #[test]
    fn the_valve_lamp_is_on_in_exactly_the_cycles_the_valve_is_open() {
        let mut rig = sorter();
        rig.command(EJECT, ON);
        pass_an_item(&mut rig);
        for _ in 0..(TIMING.delay + TIMING.blast) as usize + 5 {
            rig.step();
            assert_eq!(is_on(&rig, VALVE_LAMP), is_on(&rig, VALVE), "cycle {}", cycle(&rig));
        }
        assert_eq!(rig.edges(VALVE_LAMP).0, 1);
    }
}
