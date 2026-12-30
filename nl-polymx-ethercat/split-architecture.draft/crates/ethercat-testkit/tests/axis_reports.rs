//! What the cycle makes of what an axis's driver reports, against a driver defined here that
//! reports nothing before its axis was commanded.

use ethercat_port::axis_part::{MOVE_END, POSITION, REFERENCED};
use ethercat_port::bus_target::IN_CONTROL;
use ethercat_port::{AxisCommand, AxisFeature, AxisState, Limits, Outcome, Quantity, Reading, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisReading, Binder, Capabilities, Config, Device, DeviceIo, Factory, Identity, Local,
    Signal, SimDevice, TargetSetup, drive_command,
};
use ethercat_testkit::{Rig, ring};
use std::time::Duration;

const MODEL: &str = "COMMANDED";
const AXIS: &str = "Table";
/// The driver's one target.
const THE_AXIS: Local = 0;

/// Its axis has its reference and goes on moving from the first move on. It reports the axis as
/// it takes a command, a move with where it ends as reached already, and in every period after.
#[derive(Clone)]
struct ReportsOnceCommanded(Option<AxisReading>);

impl Factory for ReportsOnceCommanded {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn is(&self, model: &str, found: &Identity) -> bool {
        found.name == model
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.output(entry, Value::Axis(AxisState::NotHomed))?;
        }
        Ok(Box::new(self.clone()))
    }
}

impl Device for ReportsOnceCommanded {
    fn configure(&mut self, _target: Local, _setup: &TargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = &[AxisFeature::Positioning, AxisFeature::RelativePositioning];
        Ok(capabilities)
    }

    fn decode(&mut self, _inputs: &[u8], io: &mut DeviceIo) {
        if let Some(reading) = self.0 {
            io.set_axis(THE_AXIS, reading);
        }
    }

    fn apply(&mut self, _target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let standing = AxisReading { state: AxisState::Idle, referenced: true, ..AxisReading::INITIAL };
        let before = self.0.unwrap_or(standing);
        let moving = |position| AxisReading { state: AxisState::Moving, position, ..before };
        let reading = match drive_command(value)? {
            AxisCommand::MoveTo { position, .. } => moving(position),
            AxisCommand::MoveBy { distance } => moving(before.position + distance),
            _ => before,
        };
        self.0 = Some(reading);
        io.set_axis(THE_AXIS, reading);
        Ok(())
    }
}

struct SimCommanded;

impl SimDevice for SimCommanded {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.into(), vendor: 1, product: 1, revision: 1 }
    }

    /// One byte in, by which an exchange tells whether the device is there.
    fn image_sizes(&self) -> (usize, usize) {
        (1, 0)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: Duration) {}
}

fn started() -> Rig {
    let mut config = Config::new("commanded", Duration::from_millis(1));
    config.device(0, MODEL, ReportsOnceCommanded(None), (), vec![Signal::new(AXIS, ())]);
    let axis = config.axis(AXIS);
    for quantity in [Quantity::Speed, Quantity::Acceleration] {
        config.limit(axis, quantity, Limits::between(1, 100));
    }
    let mut rig = Rig::new(config, ring![SimCommanded]);
    rig.step();
    rig
}

fn part(rig: &Rig, part: &str) -> Reading {
    rig.reading(&format!("{AXIS}.{part}"))
}

fn applied(rig: &mut Rig, command: AxisCommand) {
    assert_eq!(rig.command(AXIS, Value::AxisCommand(command)), Some(Outcome::Applied), "{command:?}");
}

#[test]
fn a_measured_part_holds_no_amount_until_an_exchange_carried_one() {
    let mut rig = started();
    assert_eq!(part(&rig, POSITION), Reading { value: Value::Decimal(None), fresh_at: None });
    applied(&mut rig, AxisCommand::MoveBy { distance: 3.0 });
    assert_eq!(part(&rig, POSITION).value, Value::Decimal(Some(3.0)));
}

#[test]
fn a_move_by_a_distance_ends_that_far_from_where_the_axis_stood_when_it_was_given() {
    let mut rig = started();
    applied(&mut rig, AxisCommand::MoveBy { distance: 3.0 });
    assert_eq!(part(&rig, MOVE_END).value, Value::Decimal(Some(3.0)));
}

#[test]
fn after_a_set_up_of_the_ring_an_axis_reads_as_after_a_start_until_it_is_commanded() {
    let mut rig = started();
    let after_a_start = [rig.reading(AXIS), part(&rig, REFERENCED), part(&rig, POSITION)];
    applied(&mut rig, AxisCommand::MoveTo { position: 5.0, direction: None });
    assert_eq!(part(&rig, REFERENCED).value, Value::Digital(true));

    let set_ups = rig.sim.set_ups();
    rig.sim.lose_supply(0);
    let in_control = |rig: &Rig| rig.reading(IN_CONTROL).value == Value::Digital(true);
    rig.step_until("control is lost", 1000, |rig| !in_control(rig));
    rig.sim.return_supply(0);
    rig.step_until("the ring is set up again", 3000, in_control);
    assert_eq!(rig.sim.set_ups(), set_ups + 1);
    rig.steps(2);
    assert_eq!([rig.reading(AXIS), part(&rig, REFERENCED), part(&rig, POSITION)], after_a_start);
}
