//! What the pump makes of the port's events, on a port this test feeds by hand: it can give
//! what today's cycle never sends.

use ethercat_frontend::{ClientLimits, Message, start};
use ethercat_port::{
    BusState, Capacities, CycleEnd, Description, Origin, Port, Reading, State, TargetId, TargetInfo,
    TargetKind, Value,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ON: Value = Value::Digital(true);
const OFF: Value = Value::Digital(false);
const INPUT: TargetId = 0;

/// A machine of one digital input that reads off.
fn one_input() -> (Port, CycleEnd) {
    let input = TargetInfo {
        name: "Input".into(),
        kind: TargetKind::DigitalIn,
        origin: Origin::Wired,
        device: None,
        features: vec![],
        limits: vec![],
        unit: None,
        fault_codes: &[],
        moves_every_period: false,
    };
    let description = Description {
        machine: "one input".into(),
        boot_id: 1,
        fingerprint: 0,
        period: Duration::from_millis(1),
        targets: vec![input],
        devices: vec![],
        functions: vec![],
        ring_mismatches: vec![],
    };
    let initial = State {
        period: 0,
        at: Instant::now(),
        bus: BusState::default(),
        readings: vec![Reading { value: OFF, fresh_at: Some(0) }].into(),
    };
    let (port, cycle, _mailbox) = ethercat_port::port(Arc::new(description), initial, Capacities::default());
    (port, cycle)
}

fn publish(cycle: &mut CycleEnd, period: u64) {
    cycle.state_mut().period = period;
    cycle.publish();
}

#[tokio::test]
async fn several_changes_of_one_target_in_one_period_are_each_told_in_order() {
    let (port, mut cycle) = one_input();
    let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
    let mut client = clients.client();
    client.follow(INPUT, Duration::ZERO);
    publish(&mut cycle, 1);
    client.next().await.expect("the present reading");

    // A pulse that starts and ends within period 2: the state shows the input off, as before.
    cycle.changed(INPUT, ON, 2);
    cycle.changed(INPUT, OFF, 2);
    publish(&mut cycle, 2);

    let mut told = Vec::new();
    for _ in 0..2 {
        match client.next().await.expect("the client is connected") {
            Message::Reading { target: INPUT, reading, period } => told.push((reading.value, period)),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(told, [(ON, 2), (OFF, 2)]);
}
