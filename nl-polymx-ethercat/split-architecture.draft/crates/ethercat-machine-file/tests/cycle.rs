mod common;

use common::{
    CLAMP_VALVES, EL2008, EL4002, KEEP_CLOSED, Rig, assert_each_is_named, clamp, clamp_ring, clamp_without_its_coupler,
    devices,
};
use ethercat_devices_beckhoff::SimTerminal;
use ethercat_port::{NotReached, Outcome, Reason, Value};
use ethercat_realtime::*;
use proptest::prelude::*;
use rstest::rstest;

const ON: Value = Value::Boolean(true);

// -- machine file --

#[test]
fn a_description_without_a_ring_has_the_started_machines_targets_and_blocks_and_nothing_of_the_ring() {
    let without_a_ring = ethercat_realtime::described(clamp()).unwrap();
    let started = Rig::new(clamp()).port.description.clone();
    assert_eq!(without_a_ring.targets, started.targets);
    assert_eq!(without_a_ring.functions, started.functions);
    assert_eq!((without_a_ring.fingerprint, without_a_ring.period), (started.fingerprint, started.period));
    assert!(!started.devices.is_empty());
    assert!(without_a_ring.devices.is_empty() && without_a_ring.ring_mismatches.is_empty());
}

#[test]
fn a_machine_file_that_allows_undeclared_devices_may_leave_ring_positions_out() {
    let text =
        clamp_without_its_coupler().replace("period_us = 1000", "period_us = 1000\nallow_undeclared_devices = true");
    let mut rig = Rig::new(devices(&text));
    assert!(rig.port.description.ring_mismatches.is_empty());

    rig.step();
    let lamp = rig.send("Lamp", ON);
    rig.steps(2);
    assert_eq!(rig.outcome(lamp), Some(Outcome::Applied));
}

// -- a group of commands --

/// Every order of accepted and refused commands in two submissions of up to three, the second one
/// right behind the first. A submission of one is a command sent alone.
#[test]
fn a_command_is_rejected_when_an_earlier_one_of_its_group_was_and_whatever_came_of_any_other() {
    const NAMES: [&str; 6] = ["A", "B", "C", "D", "E", "F"];
    let mut config = clamp();
    for name in NAMES {
        config.virtual_signal(name, 0).client_writable();
    }
    let mut rig = Rig::new(config);
    rig.step();
    let sizes = (1..=3).flat_map(|first| (1..=3).map(move |second| (first, second)));
    let cases = sizes.flat_map(|sizes| (0..1 << (sizes.0 + sizes.1)).map(move |accepted: usize| (sizes, accepted)));
    for (value, ((first, second), accepted)) in (1..).zip(cases) {
        let is_accepted = |place: usize| accepted >> place & 1 == 1;
        // A level is no value of a number.
        let commands: Vec<(&str, Value)> = (0..first + second)
            .map(|place| (NAMES[place], if is_accepted(place) { Value::Integer(value) } else { ON }))
            .collect();
        let before = NAMES.map(|name| rig.reading(name).value);
        let ids: Vec<_> = [&commands[..first], &commands[first..]]
            .into_iter()
            .flat_map(|group| match group {
                [(name, value)] => vec![rig.send(name, *value)],
                group => rig.send_group(group),
            })
            .collect();
        rig.step();
        for (place, id) in ids.into_iter().enumerate() {
            let its_first = if place < first { 0 } else { first };
            let expected = match (its_first..place).all(is_accepted) {
                false => Outcome::Rejected(Reason::EarlierOfGroupRejected),
                true if is_accepted(place) => Outcome::Applied,
                true => Outcome::Rejected(Reason::WrongValueKind),
            };
            let case = format!("command {place} of {first} and {second}, accepted {accepted:b}");
            assert_eq!(rig.outcome(id), Some(expected), "{case}");
            let now = if expected == Outcome::Applied { Value::Integer(value) } else { before[place] };
            assert_eq!(rig.reading(NAMES[place]).value, now, "{case}");
        }
    }
}

// -- failures --

/// A device that fails the start when it is asked for SAFE-OP, and counts its exchanges.
struct KeptInPreOp {
    exchanges: u32,
}

const KEPT_IN_PRE_OP: &str = "KeptInPreOp";

impl SimDevice for KeptInPreOp {
    fn identity(&self) -> Identity {
        Identity { name: KEPT_IN_PRE_OP.into(), vendor: 0, product: 0, revision: 0 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (0, 0)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn enter_safe_op(&mut self) -> Result<(), String> {
        Err("asked for SAFE-OP".into())
    }

    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: std::time::Duration) {
        self.exchanges += 1;
    }
}

fn ring_of(models: &[&str]) -> Vec<Box<dyn SimDevice>> {
    let device = |model: &&str| -> Box<dyn SimDevice> {
        match *model {
            KEPT_IN_PRE_OP => Box::new(KeptInPreOp { exchanges: 0 }),
            model => Box::new(SimTerminal::new(model)),
        }
    };
    models.iter().map(device).collect()
}

const ALLOWED: bool = true;

/// Each row is a ring, whether the machine allows devices it does not declare, and the
/// differences told.
#[rstest]
#[case::the_machines(!ALLOWED, &["EK1100", "EL1008", "EL2008", "EL4002"], &[])]
#[case::another_device(!ALLOWED, &["EK1100", "EL1008", "EL1008", "EL4002"], &["position 2"])]
#[case::one_less(!ALLOWED, &["EK1100", "EL1008", "EL2008"], &["position 3"])]
#[case::two_swapped_and_one_more(
    !ALLOWED,
    &["EK1100", "EL2008", "EL1008", "EL4002", "EL1084"],
    &["position 1", "position 2", "EL1084"]
)]
#[case::one_more_allowed(ALLOWED, &["EK1100", "EL1008", "EL2008", "EL4002", KEPT_IN_PRE_OP], &[])]
#[case::two_swapped_and_one_more_allowed(
    ALLOWED,
    &["EK1100", "EL2008", "EL1008", "EL4002", "EL1084"],
    &["position 1", "position 2"]
)]
fn a_machine_is_controlled_only_on_its_own_ring_and_every_difference_is_told(
    #[case] undeclared_allowed: bool,
    #[case] models: &[&str],
    #[case] differences: &[&str],
) {
    let mut config = clamp();
    config.virtual_signal("Request", false).client_writable();
    if undeclared_allowed {
        config.allow_undeclared_devices();
    }
    let mut rig = Rig::start(config, ring_of(models), &RealtimeConfig::default()).unwrap();
    assert_each_is_named(&rig.port.description.ring_mismatches, differences);
    let found: Vec<Identity> = ring_of(models).iter().map(|device| device.identity()).collect();
    assert_eq!(rig.port.description.devices, found);

    rig.steps(2);
    let is_its_own = differences.is_empty();
    assert_eq!(rig.in_control(), is_its_own);
    let commands = [("Lamp", ON), ("Request", ON)].map(|(name, value)| rig.send(name, value));
    rig.steps(2);
    let expected = match is_its_own {
        true => Outcome::Applied,
        false => Outcome::Rejected(Reason::DevicesNotReached(NotReached::RingMismatch)),
    };
    assert_eq!(commands.map(|id| rig.outcome(id)), [Some(expected); 2]);
    // A ring that differs stays in PRE-OP.
    assert_eq!(rig.sim.exchanges(), if is_its_own { 4 } else { 0 });
    if models.ends_with(&[KEPT_IN_PRE_OP]) {
        assert_eq!(rig.sim.with_device(EL4002 + 1, |device: &mut KeptInPreOp| device.exchanges), 0);
    }
}

#[test]
fn a_bus_finds_no_device_at_a_position_that_was_not_declared_at_its_discovery() {
    let (mut bus, _) = SimBus::with_ring(clamp_ring(), std::time::Duration::from_millis(1));
    bus.discover(&[EL2008]).unwrap();

    let mut mailbox = bus.mailbox();
    assert_eq!(mailbox.sdo_read(0, 0x1018, 1), Err(MailboxError::NoSuchDevice));
    assert_ne!(mailbox.sdo_read(EL2008, 0x1018, 1), Err(MailboxError::NoSuchDevice));
}

#[test]
fn a_period_reads_every_queued_command_and_the_queue_holds_no_more_than_one_period_reads() {
    let config = RealtimeConfig { max_commands_per_period: 4, ..RealtimeConfig::default() };
    let mut rig = Rig::start(clamp(), clamp_ring(), &config).unwrap();
    rig.step();
    let target = rig.port.description.target("Lamp").unwrap();
    let submit = |rig: &mut Rig, ids: std::ops::Range<u64>| -> Vec<u64> {
        let command = |id| ethercat_port::Command { id, target, value: ON };
        ids.filter(|id| rig.port.commands.submit(command(*id)).is_ok()).collect()
    };
    let first = submit(&mut rig, 0..100);
    assert_eq!(first.len(), config.max_commands_per_period, "the rest was refused with Full");

    rig.step();
    let second = submit(&mut rig, 100..200);
    assert_eq!(second.len(), config.max_commands_per_period, "the period emptied the queue");
    rig.steps(2);
    for together in [first, second] {
        let periods: Vec<u64> = together.iter().map(|id| rig.outcomes[id].1).collect();
        assert!(together.iter().all(|id| rig.outcome(*id) == Some(Outcome::Applied)));
        assert!(periods.iter().all(|period| *period == periods[0]), "{periods:?}");
    }
}

#[test]
fn the_event_queue_holds_every_change_of_the_periods_the_front_end_may_leave_unprocessed() {
    let realtime = RealtimeConfig { max_unprocessed_periods: 5, ..RealtimeConfig::default() };
    let lost_after = |unread: u64| {
        let mut config = clamp();
        let flag = config.virtual_signal("Flag", false).read_only();
        let mut level = false;
        config.on_cycle("Toggle", move |io| {
            level = !level;
            io.set(flag, level);
        });
        let mut rig = Rig::start(config, clamp_ring(), &realtime).unwrap();
        rig.step();
        for _ in 0..unread {
            rig.cycle.step(WakeUp::ON_TIME);
        }
        rig.port.updates.wait().expect("the cycle is running").events_lost
    };
    let allowed = realtime.max_unprocessed_periods as u64;
    assert_eq!(lost_after(allowed), 0);
    assert_ne!(lost_after(allowed * 40), 0);
}

// -- the image the ring grants --

/// An EL1008 by its identity whose process image has another size.
struct Oversized(SimTerminal);

impl SimDevice for Oversized {
    fn identity(&self) -> Identity {
        self.0.identity()
    }
    fn image_sizes(&self) -> (usize, usize) {
        (2, 0)
    }
    fn sdo_read(&mut self, index: u16, sub: u8) -> Result<Vec<u8>, u32> {
        self.0.sdo_read(index, sub)
    }
    fn exchange(&mut self, _outputs: &[u8], _inputs: &mut [u8], _period: std::time::Duration) {}
}

#[test]
fn a_device_that_cant_work_with_the_image_the_ring_grants_stops_the_start_naming_it() {
    let mut ring = clamp_ring();
    ring[1] = Box::new(Oversized(SimTerminal::new("EL1008")));
    let Err(StartError::Bus(message)) = Rig::start(clamp(), ring, &RealtimeConfig::default()) else {
        panic!("expected the start to fail on the bus")
    };
    assert!(message.contains("position 1"), "{message}");
}

// -- what the clamp's function blocks refuse --

/// The clamp's valves and its guard, as the rules of its interlock and its guard have them.
#[derive(Default)]
struct Clamp {
    /// Close, then open.
    valves: [bool; 2],
    /// The end switch that reads it closed, as the last period's exchange carried it.
    is_closed: bool,
    held: bool,
}

#[derive(Debug, Clone, Copy)]
enum Clamps {
    /// The first or the second of the valves.
    Valve(usize, bool),
    /// A client applies the guard or releases it.
    Hold(bool),
}

impl Clamp {
    /// The block that refuses a command, by the first rule that does.
    fn refused_by(&self, command: Clamps) -> Option<&'static str> {
        match command {
            Clamps::Valve(valve, true) if self.valves[1 - valve] => Some(CLAMP_VALVES),
            Clamps::Valve(..) if self.held => Some(KEEP_CLOSED),
            Clamps::Hold(on) if on == self.held => Some(KEEP_CLOSED),
            Clamps::Hold(true) if !(self.valves[0] && self.is_closed) => Some(KEEP_CLOSED),
            _ => None,
        }
    }

    fn accept(&mut self, command: Clamps) {
        match command {
            Clamps::Valve(valve, level) => self.valves[valve] = level,
            Clamps::Hold(on) => self.held = on,
        }
    }
}

fn clamps() -> impl Strategy<Value = Clamps> {
    prop_oneof![
        (0..2usize, any::<bool>()).prop_map(|(valve, level)| Clamps::Valve(valve, level)),
        any::<bool>().prop_map(Clamps::Hold),
    ]
}

proptest! {
    /// Per period the level of the end switch and the commands sent.
    #[test]
    fn the_valves_are_never_both_on_and_a_client_holds_the_clamp_closed_until_it_releases_it(
        history in prop::collection::vec((prop::bool::weighted(0.8), prop::collection::vec(clamps(), 0..4)), 1..30)
    ) {
        let mut rig = Rig::new(clamp());
        rig.step();
        let mut clamp = Clamp::default();
        for (is_closed, commands) in history {
            rig.set_input(1, 0, is_closed);
            let sent: Vec<_> = commands
                .into_iter()
                .map(|command| match command {
                    Clamps::Valve(valve, level) => (command, rig.send(["Close", "Open"][valve], Value::Boolean(level))),
                    Clamps::Hold(on) => (command, rig.send(KEEP_CLOSED, Value::Boolean(on))),
                })
                .collect();
            rig.step();
            clamp.is_closed = is_closed;
            for (command, id) in sent {
                let refused_by = clamp.refused_by(command);
                match refused_by {
                    Some(block) => prop_assert!(rig.refused_by(id, block), "{:?} is not refused by {}", command, block),
                    // A valve's waits for the next exchange.
                    None => prop_assert!(matches!(rig.outcome(id), Some(Outcome::Applied) | None), "{:?}", command),
                }
                if refused_by.is_none() {
                    clamp.accept(command);
                }
            }
            let shown = ["Close", "Open", KEEP_CLOSED].map(|name| rig.reading(name).value);
            let [close, open] = clamp.valves;
            prop_assert_eq!(shown, [close, open, clamp.held].map(Value::Boolean), "the valves and the guard");
        }
    }
}
