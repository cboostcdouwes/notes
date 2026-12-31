mod common;

use common::{EL2008, clamp, clamp_ring};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_port::bus_target::CONTROL_LOSS;
use ethercat_port::{Command, EEPROM_INTERFACE_REGISTERS, MailboxError, SdoReply, Transfer, Value};
use ethercat_realtime::*;
use ethercat_testkit::wait_until_in_control;
use rstest::rstest;
use std::time::{Duration, Instant};

fn started() -> (ethercat_port::Port, CycleThread, SimHandle) {
    let config = clamp();
    let (bus, sim) = SimBus::with_ring(clamp_ring(), config.period());
    let (port, cycle) = start(config, bus, RealtimeConfig::default()).unwrap();
    (port, cycle, sim)
}

#[test]
fn the_cycle_thread_keeps_its_period_and_ends_the_port_when_stopped() {
    let period = clamp().period();
    let begin = Instant::now();
    let (mut port, cycle, _sim) = started();
    let mut last = 0;
    while last < 100 {
        last = port.updates.wait().unwrap().state.period;
    }
    let elapsed = begin.elapsed();
    assert!(elapsed >= period * 99, "100 periods of {period:?} took {elapsed:?}");
    assert!(elapsed < Duration::from_secs(5), "100 periods of {period:?} took {elapsed:?}");

    cycle.stop();
    cycle.join();
    while port.updates.wait().is_some() {}
}

/// The clamp running with its lamp on.
fn started_with_the_lamp_on() -> (ethercat_port::Port, CycleThread, SimHandle) {
    let (mut port, cycle, sim) = started();
    wait_until_in_control(&sim);
    let target = port.description.target("Lamp").unwrap();
    port.commands.submit(Command { id: 1, target, value: Value::Boolean(true) }).unwrap();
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
    let until = Instant::now() + Duration::from_secs(5);
    while sim.exchanges() < 100 {
        assert!(Instant::now() < until, "only {} exchanges while nobody reads", sim.exchanges());
        std::thread::sleep(Duration::from_millis(5));
    }
    let period = port.updates.wait().unwrap().state.period;
    assert!(period >= 80, "the reader gets the latest period, not the next one: {period}");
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

/// A register beside the EEPROM interface.
const WRITTEN: u16 = *EEPROM_INTERFACE_REGISTERS.end() + 1;

/// The clamp running, with a device at [`EL2008`] that keeps an object.
fn started_with_a_kept_object() -> (ethercat_port::Port, CycleThread) {
    let config = clamp();
    let mut ring = clamp_ring();
    let device = ring.remove(usize::from(EL2008));
    ring.insert(usize::from(EL2008), Box::new(KeepsAnObject { device, kept: Vec::new() }));
    let (bus, _sim) = SimBus::with_ring(ring, config.period());
    start(config, bus, RealtimeConfig::default()).unwrap()
}

fn read(index: u16, sub: u8) -> Transfer {
    Transfer::ReadObject { index, sub }
}

fn write(index: u16, sub: u8, data: &[u8]) -> Transfer {
    Transfer::WriteObject { index, sub, data: data.to_vec() }
}

fn read_registers(address: u16) -> Transfer {
    Transfer::ReadRegisters { address, bytes: 2 }
}

fn write_registers(address: u16, data: &[u8]) -> Transfer {
    Transfer::WriteRegisters { address, data: data.to_vec() }
}

const EEPROM: u16 = *EEPROM_INTERFACE_REGISTERS.start();
/// A position behind the ring's last device.
const NOWHERE: u16 = 42;

/// Transfers one after the other, each with its device and what it is answered with.
#[rstest]
#[case::object_read(&[(EL2008, read(0x1018, 2), Ok(product_of_the_el2008()))])]
#[case::object_written_and_read(&[
    (EL2008, write(KEPT.0, KEPT.1, &[7, 9]), Ok(vec![])),
    (EL2008, read(KEPT.0, KEPT.1), Ok(vec![7, 9])),
])]
#[case::object_the_device_lacks(&[(EL2008, read(0x6000, 1), Err(MailboxError::Abort(ABORT_NO_OBJECT)))])]
#[case::object_that_is_not_written(&[(EL2008, write(0x1018, 2, &[0]), Err(MailboxError::Abort(ABORT_READ_ONLY)))])]
#[case::registers_written_and_read_from_the_second_on(&[
    (EL2008, write_registers(WRITTEN, &[0x34, 0x12]), Ok(vec![])),
    (EL2008, read_registers(WRITTEN), Ok(vec![0x34, 0x12])),
    (EL2008, read_registers(WRITTEN + 1), Ok(vec![0x12, 0])),
])]
#[case::eeprom_interface_read_and_not_written(&[
    (EL2008, write_registers(EEPROM, &[0xff, 0xff]), Err(MailboxError::EepromInterface)),
    (EL2008, read_registers(EEPROM), Ok(vec![0, 0])),
])]
#[case::device_the_ring_lacks(&[
    (NOWHERE, read(0x1018, 2), Err(MailboxError::NoSuchDevice)),
    (NOWHERE, write(KEPT.0, KEPT.1, &[0]), Err(MailboxError::NoSuchDevice)),
    (NOWHERE, read_registers(WRITTEN), Err(MailboxError::NoSuchDevice)),
    (NOWHERE, write_registers(WRITTEN, &[1]), Err(MailboxError::NoSuchDevice)),
])]
fn the_mailbox_answers_each_transfer_outside_the_cycle(#[case] transfers: &[(u16, Transfer, SdoReply)]) {
    let (port, cycle) = started_with_a_kept_object();
    for (device, transfer, expected) in transfers {
        let (answered, answer) = std::sync::mpsc::sync_channel(1);
        let queued =
            port.mailbox.transfer(*device, transfer.clone(), Box::new(move |reply| drop(answered.send(reply))));
        let reply = queued.and_then(|()| answer.recv().expect("the mailbox thread answers"));
        assert_eq!(reply, *expected, "{transfer:?}");
    }
    cycle.stop();
    cycle.join();
}

fn product_of_the_el2008() -> Vec<u8> {
    SimTerminal::new("EL2008").identity().product.to_le_bytes().to_vec()
}

#[test]
fn a_slow_mailbox_request_doesnt_delay_a_period() {
    let (mut port, cycle, sim) = started();
    sim.set_mailbox_delay(Duration::MAX);
    let before = port.updates.wait().unwrap().state.period;
    let reply = port.mailbox.sdo_read(1, 0x1008, 0).unwrap();
    while port.updates.wait().unwrap().state.period - before < 100 {}
    assert!(reply.try_recv().is_err(), "the periods went on during the request");
    sim.set_mailbox_delay(Duration::ZERO);
    reply.recv().unwrap().unwrap();
    cycle.stop();
    cycle.join();
}

/// Returns once a set-up of the ring is under way, for a terminal that lost its supply. It lasts
/// until the test gives set-ups a time.
fn wait_for_a_set_up(sim: &SimHandle) {
    wait_until_in_control(sim);
    let set_ups = sim.set_ups();
    sim.set_ups_take(Duration::MAX);
    sim.lose_supply(EL2008);
    std::thread::sleep(OUTPUTS_LET_GO_AFTER);
    sim.return_supply(EL2008);
    let until = Instant::now() + Duration::from_secs(5);
    while sim.set_ups() == set_ups {
        assert!(Instant::now() < until, "no set-up began");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_set_up_of_the_ring_doesnt_delay_a_period() {
    let (mut port, cycle, sim) = started();
    wait_for_a_set_up(&sim);
    let exchanges = sim.exchanges();
    let before = port.updates.wait().unwrap().state.period;
    let mut during = before;
    while during - before < 100 {
        during = port.updates.wait().unwrap().state.period;
    }
    assert_eq!(sim.exchanges(), exchanges, "the periods went on during the set-up");
    let set_ups = sim.set_ups();
    sim.set_ups_take(Duration::ZERO);
    let control_loss = usize::from(port.description.target(CONTROL_LOSS).unwrap());
    let until = Instant::now() + Duration::from_secs(5);
    while port.updates.wait().unwrap().state.readings[control_loss].value != Value::Integer(0) {
        assert!(Instant::now() < until, "not in control again");
    }
    assert_eq!(sim.set_ups(), set_ups);
    cycle.stop();
    cycle.join();
}

#[test]
fn a_cycle_that_is_stopped_while_the_ring_is_set_up_ends_all_the_same() {
    let (_port, cycle, sim) = started();
    wait_for_a_set_up(&sim);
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
    let realtime = RealtimeConfig { priority: Some(1000), ..RealtimeConfig::default() };
    let result = start(config, bus, realtime);
    if cfg!(target_os = "linux") {
        assert!(matches!(result, Err(StartError::Realtime(_))), "priority 1000 is outside SCHED_FIFO's range");
    }
}
