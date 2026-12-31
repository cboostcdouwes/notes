mod common;

use common::{EL2008, clamp, clamp_ring};
use ethercat_port::bus_target::CONTROL_LOSS;
use ethercat_port::{Command, EEPROM_INTERFACE_REGISTERS, MailboxError, SdoReply, Transfer, Value};
use ethercat_realtime::*;
use ethercat_testkit::wait_until_in_control;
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

/// The clamp running with its lamp on.
fn started_with_the_lamp_on() -> (ethercat_port::Port, CycleThread, SimHandle) {
    let (mut port, cycle, sim) = started();
    wait_until_in_control(&sim);
    let target = port.description.target("Lamp").unwrap();
    port.commands.submit(Command { id: 1, target, value: Value::Digital(true) }).unwrap();
    let until = Instant::now() + Duration::from_secs(2);
    while sim.outputs(EL2008) == [0] {
        assert!(Instant::now() < until, "the lamp never came on");
        port.updates.wait().unwrap();
    }
    (port, cycle, sim)
}

#[test]
fn a_cycle_that_is_stopped_ends_once_an_exchange_carried_the_outputs_start_values() {
    let (_port, cycle, sim) = started_with_the_lamp_on();
    cycle.stop();
    cycle.join();
    assert_eq!(sim.outputs(EL2008), [0]);
}

#[test]
fn a_cycle_that_is_stopped_on_a_ring_that_does_not_exchange_ends_all_the_same() {
    let (_port, cycle, sim) = started_with_the_lamp_on();
    sim.set_failing(true);
    let stopped = Instant::now();
    cycle.stop();
    cycle.join();
    // Docker kills a process ten seconds after it told it to end.
    assert!(stopped.elapsed() < Duration::from_secs(6), "{:?}", stopped.elapsed());
    assert_ne!(sim.outputs(EL2008), [0], "an exchange was carried after all");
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

/// An object the device under [`KeepsAnObject`] does not have.
const KEPT: (u16, u8) = (0x2000, 1);

/// A simulated device that keeps what is written to [`KEPT`] and gives it back on a read.
struct KeepsAnObject {
    device: Box<dyn SimDevice>,
    kept: Vec<u8>,
}

impl SimDevice for KeepsAnObject {
    fn identity(&self) -> Identity {
        self.device.identity()
    }

    fn image_sizes(&self) -> (usize, usize) {
        self.device.image_sizes()
    }

    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        match (index, sub) == KEPT {
            true => Ok(self.kept.clone()),
            false => self.device.sdo_read(index, sub),
        }
    }

    fn sdo_write(&mut self, index: u16, sub: u8, data: &[u8]) -> Result<(), u32> {
        match (index, sub) == KEPT {
            true => Ok(self.kept = data.to_vec()),
            false => self.device.sdo_write(index, sub, data),
        }
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        self.device.exchange(outputs, inputs, period);
    }
}

/// The clamp running, with a device at [`EL2008`] that keeps an object.
fn started_with_a_kept_object() -> (ethercat_port::Port, CycleThread) {
    let config = clamp();
    let mut ring = clamp_ring();
    let device = ring.remove(usize::from(EL2008));
    ring.insert(usize::from(EL2008), Box::new(KeepsAnObject { device, kept: Vec::new() }));
    let (bus, _sim) = SimBus::with_ring(ring, config.period());
    start(config, bus, RealtimeConfig::default()).unwrap()
}

#[test]
fn the_mailbox_writes_an_object_outside_the_cycle_and_answers_with_no_bytes() {
    let (port, cycle) = started_with_a_kept_object();
    let data = vec![7, 9];
    let written = port.mailbox.sdo_write(EL2008, KEPT.0, KEPT.1, data.clone()).unwrap().recv().unwrap();
    assert_eq!(written, Ok(Vec::new()));
    let read_back = port.mailbox.sdo_read(EL2008, KEPT.0, KEPT.1).unwrap().recv().unwrap();
    assert_eq!(read_back, Ok(data));
    cycle.stop();
    cycle.join();
}

#[test]
fn a_write_the_device_refuses_or_that_has_no_device_is_answered_with_why() {
    let (port, cycle) = started_with_a_kept_object();
    // The device's identity is not written.
    let refused = port.mailbox.sdo_write(EL2008, 0x1018, 2, vec![0]).unwrap().recv().unwrap();
    assert_eq!(refused, Err(MailboxError::Abort(ABORT_READ_ONLY)));
    let nowhere = port.mailbox.sdo_write(42, KEPT.0, KEPT.1, vec![0]).unwrap().recv().unwrap();
    assert_eq!(nowhere, Err(MailboxError::NoSuchDevice));
    let kept = port.mailbox.sdo_read(EL2008, KEPT.0, KEPT.1).unwrap().recv().unwrap();
    assert_eq!(kept, Ok(Vec::new()));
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

/// Returns once a set-up of the ring is under way that takes `time`, for a terminal that lost its
/// supply.
fn wait_for_a_set_up(sim: &SimHandle, time: Duration) {
    wait_until_in_control(sim);
    sim.set_ups_take(time);
    sim.lose_supply(EL2008);
    std::thread::sleep(OUTPUTS_LET_GO_AFTER);
    sim.return_supply(EL2008);
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        // While the ring is set up nothing is exchanged.
        let exchanges = sim.exchanges();
        std::thread::sleep(Duration::from_millis(20));
        if sim.exchanges() == exchanges {
            return;
        }
        assert!(Instant::now() < until, "no set-up began");
    }
}

#[test]
fn a_set_up_of_the_ring_doesnt_delay_a_period() {
    let (mut port, cycle, sim) = started();
    let set_ups = sim.set_ups();
    wait_for_a_set_up(&sim, Duration::from_millis(500));
    let begin = Instant::now();
    let before = port.updates.wait().unwrap().state.period;
    let mut during = before;
    while during - before < 100 {
        during = port.updates.wait().unwrap().state.period;
    }
    assert!(begin.elapsed() < Duration::from_millis(400), "100 periods took {:?}", begin.elapsed());
    assert_eq!(sim.set_ups(), set_ups, "the set-up was over");
    let control_loss = usize::from(port.description.target(CONTROL_LOSS).unwrap());
    let until = Instant::now() + Duration::from_secs(5);
    while port.updates.wait().unwrap().state.readings[control_loss].value != Value::whole(0) {
        assert!(Instant::now() < until, "not in control again");
    }
    assert_eq!(sim.set_ups(), set_ups + 1);
    cycle.stop();
    cycle.join();
}

#[test]
fn a_cycle_that_is_stopped_while_the_ring_is_set_up_ends_all_the_same() {
    let (_port, cycle, sim) = started();
    wait_for_a_set_up(&sim, Duration::from_secs(30));
    let stopped = Instant::now();
    cycle.stop();
    cycle.join();
    // Docker kills a process ten seconds after it told it to end.
    assert!(stopped.elapsed() < Duration::from_secs(6), "{:?}", stopped.elapsed());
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

/// A transfer through the mailbox, waited for.
fn transferred(port: &ethercat_port::Port, device: u16, transfer: Transfer) -> SdoReply {
    let (answered, answer) = std::sync::mpsc::sync_channel(1);
    port.mailbox.transfer(device, transfer, Box::new(move |reply| drop(answered.send(reply))))?;
    answer.recv().expect("the mailbox thread answers")
}

/// A register beside the EEPROM interface.
const WRITTEN: u16 = *EEPROM_INTERFACE_REGISTERS.end() + 1;

#[test]
fn the_mailbox_writes_registers_of_a_device_outside_the_cycle_and_reads_them_back() {
    let (port, cycle, _sim) = started();
    let data = vec![0x34, 0x12];
    let write = Transfer::WriteRegisters { address: WRITTEN, data: data.clone() };
    assert_eq!(transferred(&port, EL2008, write), Ok(Vec::new()));
    let read = |address, bytes| transferred(&port, EL2008, Transfer::ReadRegisters { address, bytes });
    assert_eq!(read(WRITTEN, 2), Ok(data.clone()));
    // From the register after it on: the second byte, then what nothing wrote.
    assert_eq!(read(WRITTEN + 1, 2), Ok(vec![data[1], 0]));
    cycle.stop();
    cycle.join();
}

#[test]
fn a_register_of_a_device_the_ring_lacks_is_answered_with_why() {
    let (port, cycle, _sim) = started();
    let read = Transfer::ReadRegisters { address: WRITTEN, bytes: 2 };
    assert_eq!(transferred(&port, 42, read), Err(MailboxError::NoSuchDevice));
    let write = Transfer::WriteRegisters { address: WRITTEN, data: vec![1] };
    assert_eq!(transferred(&port, 42, write), Err(MailboxError::NoSuchDevice));
    cycle.stop();
    cycle.join();
}

#[test]
fn a_write_to_the_eeprom_interface_does_not_reach_the_device() {
    let (port, cycle, _sim) = started();
    let eeprom = *EEPROM_INTERFACE_REGISTERS.start();
    let write = Transfer::WriteRegisters { address: eeprom, data: vec![0xFF; 2] };
    assert_eq!(transferred(&port, EL2008, write), Err(MailboxError::EepromInterface));
    let read = Transfer::ReadRegisters { address: eeprom, bytes: 2 };
    assert_eq!(transferred(&port, EL2008, read), Ok(vec![0; 2]));
    cycle.stop();
    cycle.join();
}
