//! The sorter: an item passes a sensor, and when a client asked for it, a valve opens a fixed
//! number of cycles after the item left and stays open for a fixed number of cycles.
//!
//! The client decides what is ejected, in its own time. The cycle decides when, to the cycle.

use ethercat_port::Value;
use ethercat_realtime::{Config, Refusal, SequenceIo};

/// The function block's name, as a refusal names it.
pub const SORTER: &str = "Sorter";
/// The client's request to eject the next item. True until that item was ejected.
pub const EJECT: &str = "Eject";
/// True while an item is in front of the sensor.
pub const SENSOR: &str = "PalletAtA";
/// The valve's output: the looped one, so `LoopIn` reads back what left the terminal.
pub const VALVE: &str = "LoopOut";
/// Shows the valve's level to whoever stands at the machine.
pub const VALVE_LAMP: &str = "Red";

/// In cycles.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// From the cycle that saw the item gone to the cycle that opens the valve.
    pub delay: u32,
    /// How long the valve stays open.
    pub blast: u32,
}

/// Adds the sorter to the machine. An item that passes while an earlier one is being ejected
/// is not seen.
pub fn add(config: &mut Config, timing: Timing) {
    let sensor = config.input(SENSOR);
    let valve = config.output(VALVE);
    let lamp = config.output(VALVE_LAMP);
    let request = config.virtual_signal(EJECT, false).client_writable();

    // A second request while one is pending is refused.
    config.on_command(SORTER, move |io, command| {
        let requests = command.target == request.id() && command.value == Value::Digital(true);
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
