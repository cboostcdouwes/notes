mod common;

use common::{clamp, clamp_ring};
use ethercat_port::MailboxError;
use ethercat_realtime::*;
use std::time::{Duration, Instant};

fn started() -> (ethercat_port::Port, CycleThread, SimHandle) {
    let config = clamp();
    let (bus, sim) = SimBus::with_ring(clamp_ring(), config.period());
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    (port, cycle, sim)
}

#[test]
fn the_cycle_thread_keeps_its_period_and_ends_the_port_when_stopped() {
    let (mut port, cycle, _sim) = started();
    let begin = Instant::now();
    let mut last = 0;
    while last < 100 {
        last = port.updates.wait().unwrap().state.period;
    }
    let elapsed = begin.elapsed();
    assert!(
        elapsed >= Duration::from_millis(95) && elapsed < Duration::from_millis(400),
        "100 periods of 1 ms took {elapsed:?}"
    );

    cycle.stop();
    cycle.join();
    while port.updates.wait().is_some() {}
}

#[test]
fn a_stalled_reader_doesnt_stall_the_cycle() {
    let (mut port, cycle, sim) = started();
    port.updates.wait().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        sim.exchanges() >= 80,
        "only {} exchanges while the reader slept",
        sim.exchanges()
    );
    let period = port.updates.wait().unwrap().state.period;
    assert!(
        period >= 80,
        "the reader gets the latest period, not the next one: {period}"
    );
    cycle.stop();
    cycle.join();
}

#[test]
fn the_mailbox_reads_sdos_outside_the_cycle() {
    let (port, cycle, _sim) = started();
    let product = port
        .mailbox
        .sdo_read(2, 0x1018, 2)
        .unwrap()
        .recv()
        .unwrap()
        .unwrap();
    let model = ethercat_devices_beckhoff::SimTerminal::new("EL2008").identity().product;
    assert_eq!(product, model.to_le_bytes());
    let missing = port.mailbox.sdo_read(2, 0x6000, 1).unwrap().recv().unwrap();
    assert_eq!(missing, Err(MailboxError::Abort(ABORT_NO_OBJECT)));
    let nowhere = port
        .mailbox
        .sdo_read(42, 0x1018, 2)
        .unwrap()
        .recv()
        .unwrap();
    assert_eq!(nowhere, Err(MailboxError::NoSuchDevice));
    cycle.stop();
    cycle.join();
}

#[test]
fn a_slow_mailbox_request_doesnt_delay_a_period() {
    let (mut port, cycle, sim) = started();
    sim.set_mailbox_delay(Duration::from_millis(150));
    let before = port.updates.wait().unwrap().state.period;
    let reply = port.mailbox.sdo_read(1, 0x1008, 0).unwrap();
    let mut during = before;
    while reply.try_recv().is_err() {
        during = port.updates.wait().unwrap().state.period;
    }
    assert!(
        during - before >= 100,
        "only {} periods during a 150 ms mailbox request",
        during - before
    );
    cycle.stop();
    cycle.join();
}

#[test]
fn a_realtime_setup_the_os_refuses_fails_the_start() {
    let config = clamp();
    let (bus, _sim) = SimBus::with_ring(clamp_ring(), config.period());
    let realtime = RealtimeConfig {
        priority: Some(1000),
        ..RealtimeConfig::default()
    };
    let result = start(config, bus, realtime);
    if cfg!(target_os = "linux") {
        assert!(
            matches!(result, Err(StartError::Realtime(_))),
            "priority 1000 is outside SCHED_FIFO's range"
        );
    }
}

#[test]
fn a_sequence_whose_future_is_not_send_runs_on_the_cycle_thread() {
    let mut config = clamp();
    let lamp = config.output("Lamp");
    config.sequence("Blink", async move |io| {
        let level = std::rc::Rc::new(std::cell::Cell::new(false));
        loop {
            level.set(!level.get());
            io.set(lamp, level.get());
            io.next_cycle().await;
        }
    });
    let (bus, sim) = SimBus::with_ring(clamp_ring(), config.period());
    sim.record();
    let (mut port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    while port.updates.wait().unwrap().state.period < 20 {}
    cycle.stop();
    cycle.join();
    let lamp_levels: Vec<u8> = sim.recorded().iter().map(|image| image[2][0]).collect();
    let toggles = lamp_levels.windows(2).filter(|pair| pair[0] != pair[1]).count();
    assert!(toggles >= 15, "{lamp_levels:?}");
}
