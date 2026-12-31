//! SDO transfers a device asks for while the cycle runs, with a device defined here: the answer
//! in a later period, one transfer at a time, the errors, and the mailbox thread carrying them
//! out beside a running cycle thread.

use ethercat_port::bus_target::CONTROL_LOSS;
use ethercat_port::{Outcome, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, Binder, Config, Device, DeviceIo, Factory, Identity, Local, RealtimeConfig, SDO_BYTES, SdoError,
    SdoRefused, SetUpStep, Signal, SimBus, SimDevice, start,
};
use ethercat_testkit::{CountingAllocator, Rig, ring, wait_until_in_control};
use proptest::prelude::*;
use std::time::{Duration, Instant};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const MODEL: &str = "ASKER";
const PERIOD: Duration = Duration::from_millis(1);
/// The object the simulated device stores a 16-bit number in.
const STORED: u16 = 0x2000;
/// An object the simulated device does not have.
const MISSING: u16 = 0x2001;
/// An object that holds one byte more than a transfer carries.
const LONG: u16 = 0x2002;

/// What the device shows of a transfer that failed.
const TOO_LONG: i64 = -1;
const BUS: i64 = -2;

/// What `Read` and `Write` start with: the device asks for nothing at it.
const NOTHING: Value = Value::Integer(-1);

/// A device that asks for a transfer when it is told to, and shows the answer on its readings.
#[derive(Clone)]
struct Asker;

/// The signals, in the order the device declares them.
const READ: Local = 0;
const WRITE: Local = 1;
const FLOOD: Local = 2;
const VALUE: Local = 3;
const ERROR: Local = 4;
const WRITTEN: Local = 5;

impl Factory for Asker {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        let written_and_first = [
            (true, NOTHING),
            (true, NOTHING),
            (true, Value::Boolean(false)),
            (false, Value::Integer(0)),
            (false, Value::Integer(0)),
            (false, Value::Boolean(false)),
        ];
        for (entry, (written, initial)) in binder.entries().into_iter().zip(written_and_first) {
            match written {
                true => binder.output(entry, initial)?,
                false => binder.input(entry, initial)?,
            };
        }
        Ok(Box::new(Asker))
    }
}

fn refused(refusal: SdoRefused) -> Reason {
    Reason::Device(match refusal {
        SdoRefused::Pending => "pending",
        SdoRefused::TooLong => "too_long",
    })
}

impl Device for Asker {
    fn decode(&mut self, _inputs: &[u8], _io: &mut DeviceIo) {}

    /// `Read` reads the object that many indexes after `STORED`, `Write` writes its value to
    /// `STORED`, `Flood` writes one byte more than a transfer carries.
    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        if [NOTHING, Value::Boolean(false)].contains(&value) {
            return Ok(());
        }
        match target {
            READ => io.sdo_read(STORED + value.integer()? as u16, 0),
            WRITE => io.sdo_write(STORED, 0, &(value.integer()? as i16).to_le_bytes()),
            FLOOD => io.sdo_write(STORED, 0, &[0; SDO_BYTES + 1]),
            _ => return Err(Reason::ReadOnly),
        }
        .map_err(refused)
    }

    fn sdo_done(&mut self, _: u16, _: u8, answer: Result<&[u8], SdoError>, io: &mut DeviceIo) {
        match answer {
            Ok([low, high]) => io.set(VALUE, Value::Integer(i16::from_le_bytes([*low, *high]).into())),
            Ok(_) => io.set(WRITTEN, Value::Boolean(true)),
            Err(SdoError::Abort(code)) => io.set(ERROR, Value::Integer(code.into())),
            Err(SdoError::TooLong) => io.set(ERROR, Value::Integer(TOO_LONG)),
            Err(SdoError::Bus) => io.set(ERROR, Value::Integer(BUS)),
        }
    }
}

struct SimAsker {
    stored: i16,
}

impl SimDevice for SimAsker {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.into(), vendor: 1, product: 1, revision: 1 }
    }

    /// One byte in, by which an exchange tells whether the device is there.
    fn image_sizes(&self) -> (usize, usize) {
        (1, 0)
    }

    fn sdo_read(&mut self, index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        match index {
            STORED => Ok(self.stored.to_le_bytes().to_vec()),
            LONG => Ok(vec![0; SDO_BYTES + 1]),
            _ => Err(ABORT_NO_OBJECT),
        }
    }

    fn sdo_write(&mut self, index: u16, _sub: u8, data: &[u8]) -> Result<(), u32> {
        match (index, data) {
            (STORED, [low, high]) => {
                self.stored = i16::from_le_bytes([*low, *high]);
                Ok(())
            }
            _ => Err(ABORT_NO_OBJECT),
        }
    }

    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: Duration) {}
}

fn config() -> Config {
    let mut config = Config::new("asker", PERIOD);
    let signals = ["Read", "Write", "Flood", "Value", "Error", "Written"];
    let signals = signals.map(|name| Signal::new(name, ())).to_vec();
    config.device(0, MODEL, Asker, (), signals);
    config
}

fn started(stored: i16) -> Rig {
    let mut rig = Rig::new(config(), ring![SimAsker { stored }]);
    rig.step();
    rig
}

fn stored(rig: &Rig) -> i16 {
    rig.sim.with_device::<SimAsker, _>(0, |device| device.stored)
}

/// What the device asks for.
#[derive(Debug, Clone, Copy)]
enum Asks {
    /// The object of this index.
    Read(u16),
    Write(i16),
    WriteTooMuch,
}

fn asks() -> impl Strategy<Value = Asks> {
    prop_oneof![
        3 => prop::sample::select(vec![STORED, MISSING, LONG]).prop_map(Asks::Read),
        3 => (0..i16::MAX).prop_map(Asks::Write),
        1 => Just(Asks::WriteTooMuch),
    ]
}

proptest! {
    /// Per period what the device asks for.
    #[test]
    fn a_device_has_one_transfer_at_a_time_and_gets_its_answer_in_the_next_period(
        history in prop::collection::vec(prop::collection::vec(asks(), 0..3), 1..30)
    ) {
        let mut rig = started(5);
        let mut held = 5;
        // Of the readings: the value, the error, whether something was written.
        let mut shown = [Value::Integer(0), Value::Integer(0), Value::Boolean(false)];
        for asked in history {
            let mut accepted = None;
            let mut answers = Vec::new();
            for asks in asked {
                let id = match asks {
                    Asks::Read(index) => rig.send("Read", Value::Integer((index - STORED).into())),
                    Asks::Write(number) => rig.send("Write", Value::Integer(number.into())),
                    Asks::WriteTooMuch => rig.send("Flood", Value::Boolean(true)),
                };
                let refusal = match (accepted, asks) {
                    (Some(_), _) => Some(SdoRefused::Pending),
                    (None, Asks::WriteTooMuch) => Some(SdoRefused::TooLong),
                    (None, _) => None,
                };
                accepted = accepted.or(Some(asks).filter(|_| refusal.is_none()));
                answers.push((id, refusal));
            }
            rig.step();
            prop_assert_eq!(["Value", "Error", "Written"].map(|name| rig.reading(name).value), shown, "too early");
            rig.step();
            for (id, refusal) in answers {
                let expected = refusal.map_or(Outcome::Applied, |refusal| Outcome::Rejected(refused(refusal)));
                prop_assert_eq!(rig.outcome(id), Some(expected));
            }
            match accepted {
                Some(Asks::Read(STORED)) => shown[0] = Value::Integer(held.into()),
                Some(Asks::Read(LONG)) => shown[1] = Value::Integer(TOO_LONG),
                Some(Asks::Read(_)) => shown[1] = Value::Integer(ABORT_NO_OBJECT.into()),
                Some(Asks::Write(number)) => (held, shown[2]) = (number, Value::Boolean(true)),
                Some(Asks::WriteTooMuch) | None => {}
            }
            prop_assert_eq!(["Value", "Error", "Written"].map(|name| rig.reading(name).value), shown);
            let answered = match accepted {
                Some(Asks::Read(STORED)) => Some("Value"),
                Some(Asks::Read(_)) => Some("Error"),
                Some(_) => Some("Written"),
                None => None,
            };
            let period = rig.state.as_ref().map(|state| state.period);
            if let Some(answered) = answered {
                prop_assert_eq!(rig.reading(answered).fresh_at, period, "an answer is as fresh as an exchange");
            }
            prop_assert_eq!(stored(&rig), held);
        }
    }
}

#[test]
fn a_device_that_asked_while_its_ring_could_not_be_set_up_again_can_ask_once_it_is() {
    let mut config = config();
    let (control_loss, read) = (config.integer_input(CONTROL_LOSS), config.integer_output("Read"));
    config.on_cycle("ReadsInTheOutage", move |io| {
        if io.read(control_loss) != Some(0) {
            let _ = io.set(read, 0);
        }
    });
    let mut rig = Rig::new(config, ring![SimAsker { stored: 1234 }]);
    rig.steps(2);
    let tries = rig.sim.set_ups() + 1;
    rig.sim.fail_set_ups_at(Some(SetUpStep::Op));
    rig.sim.lose_supply(0);
    rig.steps(10);
    rig.sim.return_supply(0);
    rig.step_until("a set-up fails", 3000, |rig| rig.sim.set_ups() == tries);
    rig.steps(10);
    rig.sim.fail_set_ups_at(None);
    rig.step_until("the ring is set up again", 3000, Rig::in_control);
    rig.sim.with_device::<SimAsker, _>(0, |device| device.stored = 77);
    assert_eq!(rig.command("Read", Value::Integer(0)), Some(Outcome::Applied));
    rig.step();
    assert_eq!(rig.reading("Value").value, Value::Integer(77));
}

#[test]
fn the_mailbox_thread_carries_out_a_devices_transfer_beside_the_running_cycle() {
    let (bus, sim) = SimBus::with_ring(ring![SimAsker { stored: 4321 }], PERIOD);
    let (mut port, cycle) = start(config(), bus, RealtimeConfig::default()).unwrap();
    wait_until_in_control(&sim);
    let target = |name| port.description.target(name).unwrap();
    let (read, value) = (target("Read"), usize::from(target("Value")));
    let command = ethercat_port::Command { id: 1, target: read, value: Value::Integer(0) };
    port.commands.submit(command).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let update = port.updates.wait().expect("the cycle runs");
        if update.state.readings[value].value == Value::Integer(4321) {
            break;
        }
        assert!(Instant::now() < deadline, "no answer reached the device");
    }
    cycle.stop();
    cycle.join();
}

// -- invariant, not a behaviour: the cycle's side of a transfer doesn't allocate --

#[test]
fn periods_with_transfers_and_their_answers_dont_allocate() {
    let mut rig = started(1);
    let mut allocations = 0;
    for period in 0..200 {
        match period % 4 {
            0 => drop(rig.send("Read", Value::Integer(period % 3))),
            2 => drop(rig.send("Write", Value::Integer(period))),
            _ => {}
        }
        allocations += rig.step_counting_allocations();
    }
    assert_eq!(allocations, 0);
    assert_eq!(stored(&rig), 198);
}
