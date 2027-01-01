//! The cell's simulated ring, with a flipper between its valves and its end switches: on the
//! devices' own simulations every input stays off, and a sled whose flipper is never up never moves.

use ethercat_devices_beckhoff::SimTerminal;
use ethercat_machine_file::{Families, Machine};
use ethercat_realtime::{Identity, SimDevice};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long the simulated flipper takes from one end to the other.
const TURN: Duration = Duration::from_millis(500);

/// Where the flipper is: 0 is up, 1 down.
type Place = Arc<Mutex<f64>>;

/// An input terminal whose channels `up` and `down` are the flipper's end switches.
struct EndSwitches {
    terminal: SimTerminal,
    place: Place,
    up: u8,
    down: u8,
}

/// An output terminal whose channels `up` and `down` are the flipper's valves.
struct Valves {
    terminal: SimTerminal,
    place: Place,
    up: u8,
    down: u8,
}

impl SimDevice for EndSwitches {
    fn identity(&self) -> Identity {
        self.terminal.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.terminal.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.terminal.sdo_read(index, sub)
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        let place = *self.place.lock().expect("no holder panics");
        self.terminal.set_input(self.up, place <= 0.0);
        self.terminal.set_input(self.down, place >= 1.0);
        self.terminal.exchange(outputs, inputs, period);
    }
}

impl SimDevice for Valves {
    fn identity(&self) -> Identity {
        self.terminal.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.terminal.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.terminal.sdo_read(index, sub)
    }

    fn enter_pre_op(&mut self) {
        self.terminal.enter_pre_op();
    }

    fn lose_supply(&mut self) {
        self.terminal.lose_supply();
    }

    fn without_a_frame(&mut self, passed: Duration) {
        self.terminal.without_a_frame(passed);
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        self.terminal.exchange(outputs, inputs, period);
        let on = |channel: u8| f64::from(self.terminal.outputs()[0] >> channel & 1);
        let step = period.as_secs_f64() / TURN.as_secs_f64();
        let mut place = self.place.lock().expect("no holder panics");
        *place = (*place + step * (on(self.down) - on(self.up))).clamp(0.0, 1.0);
    }
}

/// The ring position and the channel the file wires a signal to.
fn wired(file: &Machine, name: &str) -> Result<(usize, u8), String> {
    let signal = file.signals.iter().find(|signal| signal.name == name).ok_or(format!("no signal {name}"))?;
    let channel = signal.config.get("channel").and_then(|channel| u8::try_from(channel.as_integer()?).ok());
    Ok((signal.device.into(), channel.ok_or(format!("{name} has no channel"))?))
}

/// The simulated devices of the file, with the flipper up and the gripper not pressed.
pub fn ring_with_a_flipper(file: &Machine, families: &Families) -> Result<Vec<Box<dyn SimDevice>>, String> {
    let mut ring = families
        .simulated_ring(file)
        .map_err(|missing| missing.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))?;
    let terminal = |device: usize| SimTerminal::new(&file.devices[device].model);
    let place = Place::default();

    let [(switches, up), (_, down)] = [wired(file, "FlipperAtUp")?, wired(file, "FlipperAtDown")?];
    ring[switches] = Box::new(EndSwitches { terminal: terminal(switches), place: place.clone(), up, down });
    let [(valves, up), (_, down)] = [wired(file, "FlipperUp")?, wired(file, "FlipperDown")?];
    ring[valves] = Box::new(Valves { terminal: terminal(valves), place, up, down });

    // Its contact is closed until it is pressed.
    let (gripper, contact) = wired(file, "RobotGripperPressed")?;
    let mut contacts = terminal(gripper);
    contacts.set_input(contact, true);
    ring[gripper] = Box::new(contacts);
    Ok(ring)
}
