//! What the targets of a machine are to a client: what they hold and who writes them, whether a
//! device, a function block or the cycle has them.

mod common;

use common::{Rig, clamp_stating, devices};
use ethercat_port::bus_target::{CYCLE_TIME, EXCHANGE_FAILED, OVERRUNS};
use ethercat_port::{AxisCommand, AxisState, Origin, Outcome, Reason, TargetKind, Value};
use rstest::rstest;

/// The clamp with an output in volts and with signals of function blocks.
fn machine() -> Rig {
    let dimmer = "signal.Dimmer = { device = 3, channel = 0, scale = { unit = 'V', device = 100 } }";
    let mut config = devices(&clamp_stating(dimmer));
    config.virtual_signal("Request", false).client_writable();
    config.virtual_signal("Busy", false).read_only();
    config.virtual_signal("Setpoint", 0).client_writable();
    config.virtual_signal("Count", 0).read_only();
    config.virtual_signal("Amount", 0.0).client_writable();
    config.virtual_signal("Average", 0.0).read_only();
    common::started(config)
}

/// The targets a client writes. Every other one only the server writes.
const WRITTEN_BY_CLIENTS: [&str; 8] = ["Close", "Open", "Lamp", "Light", "Dimmer", "Request", "Setpoint", "Amount"];

#[test]
fn every_target_takes_values_of_its_own_kind_where_a_client_writes_it_and_none_elsewhere() {
    let mut rig = machine();
    rig.step();
    for target in rig.port.description.clone().targets.iter() {
        let written = WRITTEN_BY_CLIENTS.contains(&&*target.name);
        assert_eq!(target.writable, written, "{}", target.name);
        for (kind, value) in [
            (Some(TargetKind::Boolean), Value::Boolean(true)),
            (Some(TargetKind::Integer), Value::Integer(40)),
            (Some(TargetKind::Float), Value::Float(Some(40.0))),
            // No value, and what only an axis has.
            (None, Value::Float(None)),
            (None, Value::Axis(AxisState::Idle)),
            (None, Value::AxisCommand(AxisCommand::Stop)),
        ] {
            let before = rig.reading(&target.name).value;
            let id = rig.send(&target.name, value);
            rig.steps(2);
            let expected = match kind == Some(target.kind) {
                _ if !written => Outcome::Rejected(Reason::ReadOnly),
                true => Outcome::Applied,
                false => Outcome::Rejected(Reason::WrongValueKind),
            };
            assert_eq!(rig.outcome(id), Some(expected), "{value:?} to {}", target.name);
            if written {
                let holds = if expected == Outcome::Applied { value } else { before };
                assert_eq!(rig.reading(&target.name).value, holds, "{value:?} to {}", target.name);
            }
        }
    }
}

/// A measurement is told without an event at each of its changes.
const MEASUREMENT: bool = true;

#[rstest]
#[case::level_of_a_device("Closed", TargetKind::Boolean, Origin::Wired, false)]
#[case::counts_of_a_device("Light", TargetKind::Integer, Origin::Wired, false)]
#[case::volts_of_a_device("Dimmer", TargetKind::Float, Origin::Wired, false)]
#[case::level_of_a_function("Busy", TargetKind::Boolean, Origin::Virtual, false)]
#[case::integer_of_a_function("Count", TargetKind::Integer, Origin::Virtual, false)]
#[case::float_a_client_writes("Amount", TargetKind::Float, Origin::Virtual, false)]
#[case::float_only_a_function_writes("Average", TargetKind::Float, Origin::Virtual, MEASUREMENT)]
#[case::condition_of_the_ring(EXCHANGE_FAILED, TargetKind::Boolean, Origin::Virtual, false)]
#[case::count_of_the_cycle(OVERRUNS, TargetKind::Integer, Origin::Virtual, false)]
#[case::time_of_the_cycle(CYCLE_TIME, TargetKind::Float, Origin::Virtual, MEASUREMENT)]
fn a_target_is_described_by_what_it_holds(
    #[case] name: &str,
    #[case] kind: TargetKind,
    #[case] origin: Origin,
    #[case] measurement: bool,
) {
    let rig = machine();
    let target = rig.described(name);
    assert_eq!((target.kind, target.origin, target.is_measurement()), (kind, origin, measurement));
}
