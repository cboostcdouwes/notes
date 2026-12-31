//! What takes the power off the drives waits until every axis stands: a set-up of the ring, and
//! the end of a cycle that is stopped. On the simplest drive with a speed.

use ethercat_port::{AxisCommand, AxisFeature, AxisState, Command, Limits, Outcome, Quantity, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisReading, AxisTargetSetup, Binder, Capabilities, Config, Device, DeviceIo, Factory, Identity,
    Local, RealtimeConfig, Signal, SimBus, SimDevice, drive_command, start,
};
use ethercat_testkit::{Rig, ring, wait_until_in_control};
use std::time::{Duration, Instant};

const MODEL: &str = "BRAKES-SLOWLY";
const AXIS: &str = "Table";
/// The axis's ring position, and that of another device.
const DRIVE: u16 = 0;
const ANOTHER: u16 = 1;
/// The driver's one target.
const THE_AXIS: Local = 0;

/// What the driver asks its drive for, as the byte an exchange carries.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Asks {
    Off = 0,
    Move = 1,
    Stop = 2,
}

/// The drive's speed in a move, and how many periods of a stop take one of it: longer altogether
/// than the server takes to set up a ring whose devices are all there.
const SPEED: u8 = 150;
const PERIODS_PER_STEP: u32 = 10;

/// Its axis always has its reference, and is on from the first move until it is disabled.
#[derive(Clone)]
struct Driver(Asks);

impl Factory for Driver {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.output(entry, Value::Axis(AxisState::Disabled))?;
        }
        Ok(Box::new(self.clone()))
    }
}

impl Device for Driver {
    fn configure_axis(&mut self, _axis: Local, _setup: &AxisTargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = &[AxisFeature::Positioning];
        Ok(capabilities)
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        let state = if inputs[0] == 0 { AxisState::Idle } else { AxisState::Moving };
        io.set_axis(THE_AXIS, AxisReading { state, speed: inputs[0].into(), referenced: true, ..AxisReading::INITIAL });
    }

    fn apply(&mut self, _target: Local, value: Value, _io: &mut DeviceIo) -> Result<(), Reason> {
        self.0 = match drive_command(value)? {
            AxisCommand::MoveTo { .. } => Asks::Move,
            AxisCommand::Disable => Asks::Off,
            AxisCommand::Stop if self.0 == Asks::Move => Asks::Stop,
            _ => self.0,
        };
        Ok(())
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs[0] = self.0 as u8;
    }
}

/// The simulated drive, whose input is its axis's speed.
#[derive(Default)]
struct Drive {
    speed: u8,
    /// Periods since the drive was asked to stop.
    braking_for: u32,
    /// The speed at which its power was taken off.
    switched_off_at: Option<u8>,
}

impl SimDevice for Drive {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.into(), vendor: 1, product: 1, revision: 1 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (1, 1)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], _period: Duration) {
        if outputs[0] == Asks::Move as u8 {
            *self = Drive { speed: SPEED, ..Drive::default() };
        } else if outputs[0] == Asks::Stop as u8 {
            self.braking_for += 1;
            let slower = self.braking_for.is_multiple_of(PERIODS_PER_STEP);
            self.speed = self.speed.saturating_sub(slower.into());
        } else {
            self.switched_off_at.get_or_insert(self.speed);
            self.speed = 0;
        }
        inputs[0] = self.speed;
    }
}

fn config() -> Config {
    let mut config = Config::new("brakes slowly", Duration::from_millis(1));
    config.device(DRIVE, MODEL, Driver(Asks::Off), (), vec![Signal::new(AXIS, ())]);
    config.device(ANOTHER, MODEL, Driver(Asks::Off), (), vec![Signal::new("Another", ())]);
    let axis = config.axis(AXIS);
    for quantity in [Quantity::Speed, Quantity::Acceleration] {
        config.limit(axis, quantity, Limits::between(1, 100));
    }
    config
}

fn drives() -> Vec<Box<dyn SimDevice>> {
    ring![Drive::default(), Drive::default()]
}

const MOVE: Value = Value::AxisCommand(AxisCommand::MoveTo { position: 1.0, direction: None });

#[test]
fn a_ring_is_not_set_up_again_before_every_axis_stands() {
    let mut rig = Rig::new(config(), drives());
    rig.steps(2);
    assert_eq!(rig.command(AXIS, MOVE), Some(Outcome::Applied));
    let set_ups = rig.sim.set_ups();
    // A dip of the supply: the device is there again when the server first looks.
    rig.sim.lose_supply(ANOTHER);
    rig.sim.return_supply(ANOTHER);
    let mut before = SPEED;
    rig.step_until("the ring is set up again", 3000, |rig| {
        let set_up = rig.sim.set_ups() > set_ups;
        if !set_up {
            before = rig.sim.with_device::<Drive, _>(DRIVE, |drive| drive.speed);
        }
        set_up
    });
    assert_eq!(before, 0);
}

#[test]
fn a_cycle_that_is_stopped_ends_once_every_axis_stands_and_is_switched_off() {
    let config = config();
    let (bus, sim) = SimBus::with_ring(drives(), config.period());
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    let target = port.description.target(AXIS).unwrap();
    let mut commands = port.commands;
    commands.submit(Command { id: 1, target, value: MOVE }).unwrap();
    let speed = || sim.with_device::<Drive, _>(DRIVE, |drive| drive.speed);
    let until = Instant::now() + Duration::from_secs(5);
    while speed() == 0 {
        assert!(Instant::now() < until, "the axis never moved");
        std::thread::sleep(Duration::from_millis(1));
    }
    cycle.stop();
    cycle.join();
    assert_eq!(sim.with_device::<Drive, _>(DRIVE, |drive| drive.switched_off_at), Some(0));
}
