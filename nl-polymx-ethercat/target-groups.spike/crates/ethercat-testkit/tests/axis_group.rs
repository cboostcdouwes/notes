//! What an axis reports as a group of plain targets, with a driver defined here that reports
//! what a test gives it.

use ethercat_port::{AxisCommand, AxisFeature, AxisReading, AxisState, Reason, Role, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, Binder, Capabilities, Config, Device, DeviceIo, Factory, Identity, Linear,
    Local, Signal, SimDevice, StartError, TargetSetup,
};
use ethercat_testkit::{Rig, ring};
use std::num::NonZeroU32;
use std::time::Duration;

const MODEL: &str = "SCRIPTED";
const AXIS: &str = "Table";
const BOTH: &[Role] = &[Role::Torque, Role::SafeTorqueOff];

/// An axis driver that declares these roles beyond every axis's, and reports these readings,
/// one per period, the last one from then on.
#[derive(Clone)]
struct Scripted(&'static [Role], Vec<AxisReading>);

impl Factory for Scripted {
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
            let axis = binder.axis(entry, self.0, &[(7, "too hot")])?;
            binder.unit(axis, "inc");
        }
        Ok(Box::new(self.clone()))
    }
}

impl Device for Scripted {
    fn configure(&mut self, _target: Local, _setup: &TargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = &[AxisFeature::Positioning];
        Ok(capabilities)
    }

    fn decode(&mut self, _inputs: &[u8], io: &mut DeviceIo) {
        let reading = if self.1.len() > 1 { self.1.remove(0) } else { self.1[0] };
        io.report_axis(0, reading);
    }

    fn apply(&mut self, _target: Local, _value: Value, _io: &mut DeviceIo) -> Result<(), Reason> {
        Ok(())
    }
}

struct SimScripted;

impl SimDevice for SimScripted {
    fn identity(&self) -> Identity {
        Identity {
            name: MODEL.into(),
            vendor: 1,
            product: 1,
            revision: 1,
        }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (0, 0)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: Duration) {}
}

fn reporting(roles: &'static [Role], readings: &[AxisReading]) -> Config {
    let mut config = Config::new("scripted", Duration::from_millis(1));
    let driver = Scripted(roles, readings.to_vec());
    config.device(0, MODEL, driver, (), vec![Signal::new(AXIS, ())]);
    config
}

fn stepped(config: Config) -> Rig {
    let mut rig = Rig::new(config, ring![SimScripted]);
    rig.step();
    rig
}

/// The name of the axis's member with this role.
fn member(rig: &Rig, role: Role) -> Option<String> {
    let description = &rig.port.description;
    let target = description.group(AXIS).unwrap().member(role)?;
    Some(description.targets[usize::from(target)].name.clone())
}

fn value(rig: &Rig, role: Role) -> Value {
    rig.reading(&member(rig, role).unwrap()).value
}

const IDLE: AxisReading = AxisReading { state: AxisState::Idle, ..AxisReading::INITIAL };

#[test]
fn an_axis_has_a_member_for_its_torque_and_its_safe_torque_off_only_where_its_driver_reports_them() {
    let has = |roles| {
        let rig = stepped(reporting(roles, &[IDLE]));
        BOTH.iter().map(|role| member(&rig, *role).is_some()).collect::<Vec<_>>()
    };
    assert_eq!(has(BOTH), [true, true]);
    assert_eq!(has(&[Role::Torque]), [true, false]);
    assert_eq!(has(&[]), [false, false]);
}

#[test]
fn each_amount_of_a_converted_axis_reads_converted_and_in_its_unit_a_torque_as_the_drives() {
    let reading = AxisReading { position: 4000, speed: -2000, torque: Some(30), ..IDLE };
    let mut config = reporting(BOTH, &[reading]);
    let axis = config.axis(AXIS);
    config.convert(axis, Linear::new(NonZeroU32::new(1000).unwrap(), "mm"));
    let rig = stepped(config);
    let shown = |role| {
        let description = &rig.port.description;
        let target = description.group(AXIS).unwrap().member(role).unwrap();
        let unit = description.targets[usize::from(target)].unit.as_deref();
        (value(&rig, role), unit)
    };
    assert_eq!(shown(Role::Position), (Value::Measurement(Some(4.0)), Some("mm")));
    assert_eq!(shown(Role::Speed), (Value::Measurement(Some(-2.0)), Some("mm/s")));
    assert_eq!(shown(Role::Torque).0, Value::Measurement(Some(30.0)));
}

#[test]
fn the_axis_reads_as_the_last_command_it_took_as_given_and_its_last_move_end_likewise() {
    let mut config = reporting(&[], &[IDLE]);
    let axis = config.axis(AXIS);
    config.convert(axis, Linear::new(NonZeroU32::new(1000).unwrap(), "mm"));
    let mut rig = stepped(config);
    assert_eq!(rig.reading(AXIS).value, Value::AxisCommand(AxisCommand::Disable));
    let given = Value::AxisCommand(AxisCommand::MoveBy {
        distance: 3,
        speed: None,
        acceleration: None,
    });
    rig.command(AXIS, given);
    assert_eq!(rig.reading(AXIS).value, given);
    assert_eq!(value(&rig, Role::LastMoveEnd), Value::Measurement(Some(3.0)));
}

#[test]
fn a_safe_torque_off_input_that_is_not_known_any_more_is_not_fresh_and_a_torque_has_no_value() {
    let known = AxisReading { torque: Some(1), safe_torque_off: Some(true), ..IDLE };
    let mut rig = stepped(reporting(BOTH, &[known, IDLE]));
    let input = member(&rig, Role::SafeTorqueOff).unwrap();
    assert_eq!(rig.reading(&input).fresh_at, Some(1));
    assert_eq!(rig.axis(AXIS).safe_torque_off, Some(true));
    rig.step();
    assert_eq!(rig.reading(&input).fresh_at, Some(1));
    assert_eq!(rig.axis(AXIS).safe_torque_off, None);
    assert_eq!(value(&rig, Role::Torque), Value::Measurement(None));
}

#[test]
fn a_state_and_a_fault_code_are_events_with_a_meaning_and_a_position_and_a_speed_are_none() {
    let moving = AxisReading { state: AxisState::Moving, position: 5, speed: 9, ..IDLE };
    let failed = AxisReading { state: AxisState::Error, fault_code: Some(7), ..moving };
    let mut rig = stepped(reporting(&[], &[IDLE, moving, failed]));
    rig.steps(3);
    let changes = |role| rig.changes(&member(&rig, role).unwrap());
    let states = [AxisState::Idle, AxisState::Moving, AxisState::Error];
    assert_eq!(changes(Role::State), states.map(|state| Value::Number(state.number())));
    assert_eq!(changes(Role::FaultCode), [Value::Number(7)]);
    assert_eq!(changes(Role::Position), []);
    assert_eq!(changes(Role::Speed), []);
    let description = &rig.port.description;
    let code = description.group(AXIS).unwrap().member(Role::FaultCode).unwrap();
    assert!(description.targets[usize::from(code)].meaning(7).is_some());
}

#[test]
fn a_conversion_of_one_member_of_an_axis_stops_the_start() {
    let mut config = reporting(&[], &[IDLE]);
    let held = config.input(&format!("{AXIS}.held"));
    config.convert(held, ethercat_realtime::Inverted);
    let started = Rig::start(config, ring![SimScripted]);
    assert!(matches!(started.err(), Some(StartError::Config(problems)) if problems.len() == 1));
}
