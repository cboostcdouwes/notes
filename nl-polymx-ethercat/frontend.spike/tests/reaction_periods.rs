//! Periods from an input's change on the ring to the output that reacts to it on the ring, by
//! where the reacting code runs. One step of the rig is one period.

use ethercat_devices_beckhoff::{Channel, NoConfig, SimTerminal, Terminals};
use ethercat_port::Value;
use ethercat_realtime::{Config, Signal};
use ethercat_testkit::{Rig, ring};
use std::time::Duration;

const INPUTS: u16 = 1;
const OUTPUTS: u16 = 2;

fn machine() -> Config {
    let mut config = Config::new("spike", Duration::from_millis(10));
    config.device(0, "EK1100", Terminals, NoConfig {}, vec![]);
    let at_down = vec![Signal::new("AtDown", Channel::new(0))];
    config.device(INPUTS, "EL1008", Terminals, NoConfig {}, at_down);
    let vacuum = vec![Signal::new("Vacuum", Channel::new(0))];
    config.device(OUTPUTS, "EL2008", Terminals, NoConfig {}, vacuum);
    config
}

fn start(config: Config) -> Rig {
    let ring = ring![
        SimTerminal::new("EK1100"),
        SimTerminal::new("EL1008"),
        SimTerminal::new("EL2008"),
    ];
    let mut rig = Rig::new(config, ring);
    rig.steps(3);
    rig
}

/// Sets the input on the ring, then steps until the output is on the ring. `react` runs after
/// every period, as code above the port does; `late` is how many periods pass before it sees a
/// period's state. The number of periods stepped.
fn periods_until_the_output(mut rig: Rig, late: usize, react: bool) -> usize {
    rig.sim.with_device::<SimTerminal, _>(INPUTS, |terminal| terminal.set_input(0, true));
    let mut seen_at = None;
    let mut sent = false;
    for period in 1..20 {
        rig.step();
        if rig.reading("AtDown").value == Value::Digital(true) && seen_at.is_none() {
            seen_at = Some(period);
        }
        if react && !sent && seen_at.is_some_and(|seen| period >= seen + late) {
            rig.send("Vacuum", Value::Digital(true));
            sent = true;
        }
        if rig.sim.outputs(OUTPUTS)[0] & 1 != 0 {
            return period;
        }
    }
    panic!("the output never came on");
}

#[test]
fn reaction_periods_by_where_the_code_runs() {
    let mut config = machine();
    let (at_down, vacuum) = (config.input("AtDown"), config.output("Vacuum"));
    config.on_cycle("VacuumFollowsAtDown", move |io| {
        io.set(vacuum, io.read(at_down) == Some(true));
    });
    let in_the_cycle = periods_until_the_output(start(config), 0, false);
    let on_the_ports_reader = periods_until_the_output(start(machine()), 0, true);
    let one_queue_further = periods_until_the_output(start(machine()), 1, true);
    println!("function block in the cycle:        {in_the_cycle} periods");
    println!("code on the thread reading the port: {on_the_ports_reader} periods");
    println!("code one queue and thread further:   {one_queue_further} periods");
    assert_eq!((in_the_cycle, on_the_ports_reader, one_queue_further), (2, 3, 4));
}
