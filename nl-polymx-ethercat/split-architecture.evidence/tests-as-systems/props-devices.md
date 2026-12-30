# Combining tests: devices (area `devices`)

Copy: `props-devices`. Two groups are built, both in `ethercat-devices-beckhoff`: 101 tests became 65, 2604 lines
became 2391 (the test files for the EK1960 and the EL6224, and `src/ek1960.rs`). Three properties replace 39 tests.
The drivers' code is unchanged. The faults were put into the two drivers only; nothing below about the other
crates is measured, their line counts after are estimates.

## The groups

| System | Properties | Replaces | Stays, and why | Lines | Lost | Verdict |
|---|---|---|---|---|---|---|
| **EL6224 ports and their sensors** (built) | Every signal of a port reads what its sensor sent last; out of operation it has no measurement, no side of the range, and its levels, numbers and control signal grow old. A sensor that is absent, another one, or of another length never operates. | 19: 11 in `el6224_ilr1040.rs`, 8 in `el6224_profile.rs` | names and units, start-up writes, refusals, a sensor model of another crate, several channels | 985 -> 934 | a name per rule; the rules are rows of one table instead | **do** |
| **EK1960 signals and stop latch** (built) | Every signal reads the last exchange; its `at_stop` part reads the last exchange the trigger fell in; `stop` is on while the trigger is low. Every output is its own bit. Both wherever the safety project puts them. | 15 in `tests/ek1960.rs`, 5 unit tests | the rig's mapping v3 and v5 and bit 32 (recorded), refusals, no write to the controller, timing of a command, the lamp function | 1619 -> 1457 | as above | **do** |
| Light lift: a command and the pair's state | Table: every pair of light states gives the lift's state; every command in every pair gives these commands to the lights or this refusal | 6 of `machine.rs`: both fault resets, speed/torque, hold/resume, move-by, height outside the travel | the move of both lights, one light refuses, lost supply, stopped cycle, limits and offset from the file: they need the ring | 58 -> ~55 | that the refused command reaches no light on a ring | **do** next: `LightLift::commands` and `reading` are pure, so no thread and no waiting |
| Supervision of the machine's outputs | Every output 0.0.5 supervises keeps its level while the heartbeat toggles, and has its fallback and refuses commands once quiet | 3, `while_a_client_...`, `without_a_heartbeat_...`, `a_command_to_a_supervised_...` (they try one output) | the sled stops when quiet; the list equals 0.0.5's | 34 -> ~25 | nothing | **do** |
| Rules `machine.rs` repeats | none: delete | 4: second interlock member, bypass of the protection, signal on another channel, refused device table. Each rule has a generic test (`cycle.rs`, `ix7nh.rs`, the drivers) | the vacuum interlock over two terminals; the sled/flipper tests, which check the names and the stretch in the file | 41 -> 0 | nothing found by reading | **do** |
| Functions only the tests have (green lamp, flipper hold, ejector) | none: delete, as `out/tests.md` idea 4 | 6 | - | ~175 -> 0 | the allocation test then runs without them | **do** |
| Sled and flipper collision protection | Never does the axis go on moving while the actuator is lowered or not confirmed clear, over any history | the property belongs on the generic block (`ix7nh.rs:3555-3740`, area `axis`), not here | both machine tests: hardware protection | - | - | **don't** here |
| Lost supply | Every device in turn loses its supply at work, and the machine starts anew | 3 `the_machine_goes_on_after_...` | set-up only after braking; the two `every_driver_begins_anew_...`, already a property over all drivers | 25 -> ~15 | light in a move needs its own set-up | **maybe**: running time not measured |
| Refusals before the bus is touched (EK1960 9, EL6224 7) | one row per refusal, each its own named test by macro, as `cycle.rs` in `tests-cycle` | 0 (same tests, shorter) | - | ~90 -> ~50 | - | **maybe** |
| Smart Sensor Profile: limits and substitutes | Table B.8/B.9: bits, value, side, per kind of measurement | 6 in `smart_sensor.rs` (three "within the limits", two "side", "last value") | octet positions: exact layouts of the profile | ~95 -> ~50 | - | **do**, small |
| Smart Sensor Profile: positions | round trip with the simulated sensor | none | all: driver and simulated sensor share `shape()`, so a round trip cannot find a wrong position | - | - | **don't** |
| ILR1040, plain terminals, machine in code | - | none | already tables over all flags, or one test per rule | - | - | **don't** |
| Translation of the 0.0.5 files | - | none | each compares other keys of the source; no common property | - | - | **don't** |
| Recorder and replay | - | none | already "same through the wrapper / in the replay" on the whole machine | - | - | **don't** |
| Demos | blinker: lamp = half periods since switched on is even | 4 of 5 | comet, sorter: a model is as long as the program; they are examples to read | 36 -> ~20 | the demo's tests as an example | **maybe** |

## Built: the ports of an EL6224 (`tests/el6224_ports.rs`)

One master with an ILR1040, an empty port and two sensors with a control signal. Random: which sensor is plugged in at
the start, then measurements, cables pulled and plugged, control signals, failed exchanges. The model:

```rust
/// One fitted port, as far as its signals depend on it.
struct Port {
    /// The sensor in it is the expected one.
    expected: bool,
    plugged: bool,
    measures: Measures,
    /// The control signal as commanded.
    switched_off: bool,
    /// What the sensor sent last, and in which period; `None` before it ever did.
    sent: Option<(Measures, u64)>,
}

impl Port {
    fn operates(&self) -> bool {
        self.expected && self.plugged
    }

    /// An exchange that works, in this period.
    fn exchange(&mut self, period: u64) {
        if self.operates() {
            let off = Measures { distance: Measured::Nothing, switching: [false; 2], ..self.measures };
            self.sent = Some((if self.switched_off { off } else { self.measures }, period));
        }
    }

    /// The table: each signal of the port with what it reads and the period it is fresh of, after
    /// the last working exchange, that of the period `exchanged`; `period` is this one. A value of
    /// `None` is not known, and only its freshness is told. A condition is always fresh.
    ///
    /// | | in operation | out of operation |
    /// |---|---|---|
    /// | a measurement | what the sensor sent | none |
    /// | below range, above range | the side the sensor told | off |
    /// | a level, a number | what the sensor sent | what it sent last, as old as that is |
    /// | the control signal | as commanded | the same, as old as the last operation |
    /// | out of operation | off | on |
    fn reads(&self, laser: bool, exchanged: u64, period: u64) -> Vec<(&'static str, Option<Value>, Option<u64>)> {
        let level = |level| Some(Value::Digital(level));
        let now = self.sent.filter(|_| self.operates()).map(|(sent, _)| sent.distance);
        let distance = match now {
            Some(Measured::Value(distance)) => Some(distance),
            _ => None,
        };
        let last = self.sent.map(|(_, period)| period);
        let of_last = |read: fn(Measures) -> Value| self.sent.map(|(sent, _)| read(sent));
        let mut reads = vec![
            ("", Some(Value::Decimal(distance)), Some(exchanged)),
            (".below_range", level(now == Some(Measured::BelowRange)), Some(period)),
            (".above_range", level(now == Some(Measured::AboveRange)), Some(period)),
            (".out_of_operation", level(!self.operates()), Some(period)),
            (".SSC.1", of_last(|sent| Value::Digital(sent.switching[0])), last),
            (".SSC.2", of_last(|sent| Value::Digital(sent.switching[1])), last),
        ];
        match laser {
            true => reads.push((".quality", of_last(|sent| Value::Number(sent.quality.into())), last)),
            false => reads.extend([
                (".Uncertainty", of_last(|sent| Value::Digital(sent.uncertain)), last),
                (".CSC", level(self.switched_off), last),
            ]),
        }
        reads
    }
}

```

And the property:

```rust
    /// One period, after which every signal of every port reads as its table says.
    fn period(&mut self, exchange_works: bool, happens: Option<Happens>) -> Result<(), TestCaseError> {
        self.rig.sim.set_failing(!exchange_works);
        let period = self.rig.state.as_ref().map_or(1, |state| state.period + 1);
        if exchange_works {
            self.exchanged = period;
            self.ports.iter_mut().for_each(|port| port.exchange(period));
        }
        // Taken after the period's exchange: the next one carries it to the sensor.
        if let Some(Happens::Control(port, off)) = happens {
            self.rig.send(&format!("{}.CSC", PORTS[port].1), Value::Digital(off));
            self.ports[port].switched_off = off;
        }
        let allocations = self.rig.step_counting_allocations();
        prop_assert_eq!(allocations, 0, "allocations in period {}", period);
        for (port, (number, signal)) in self.ports.iter().zip(PORTS) {
            for (part, value, fresh_at) in port.reads(number == LASER, self.exchanged, period) {
                let read = self.rig.reading(&format!("{signal}{part}"));
                prop_assert_eq!(read.fresh_at, fresh_at, "{}{} is fresh of, in period {}", signal, part, period);
                if let Some(value) = value {
                    prop_assert_eq!(read.value, value, "{}{} in period {}", signal, part, period);
                }
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn every_signal_of_a_port_reads_what_its_sensor_sent_last_and_no_measurement_out_of_operation(
        plugged in plugged(),
        history in history(),
    ) {
        let mut system = System::started(plugged);
        system.period(true, None)?;
        for (failing, happens) in history {
            for _ in 0..failing {
                system.period(false, None)?;
            }
            system.happens(happens);
            system.period(true, Some(happens))?;
        }
    }
}
```

## Built: the EK1960 (`tests/ek1960.rs`)

Random: which input is the trigger, which are `active_low`, the order, padding and PDOs of the mapping, and what the logic
sends each period. The model is one line, `fell`, over the list of exchanges; the driver keeps a state instead.

```rust
    /// The stop trigger falls in the exchange that carries it low after one that carried it high;
    /// `at_stop` is what that exchange carried, and `stop` is on while the trigger is low.
    #[test]
    fn every_signal_reads_the_last_exchange_and_its_at_stop_part_the_last_one_the_trigger_fell_in(
        declared in declared(),
        project in project(),
        history in history(),
    ) {
        let pdos: Vec<(u16, &[u32])> = (0x1BF0..).zip(project.0.iter().map(Vec::as_slice)).collect();
        let mut rig = started_on(&declared.machine(), |sim| sim.set_mapping(&pdos, &[(0x17F0, &[0xF788_0008])]));
        let mut exchanged: Vec<(u64, Sent)> = Vec::new();
        for (period, sent) in (1..).zip(history) {
            rig.sim.set_failing(sent.is_none());
            if let Some(sent) = sent {
                ek1960(&rig, |sim| {
                    INPUTS.iter().zip(sent.wires).for_each(|((_, channel), level)| sim.set_input(*channel, level));
                    BLOCKS.iter().zip(sent.blocks).for_each(|((_, sub), (state, diag))| sim.set_block(*sub, state, diag));
                });
                exchanged.push((period, sent));
            }
            prop_assert_eq!(rig.step_counting_allocations(), 0, "allocations in period {}", period);

            let high = |exchange: &(u64, Sent)| declared.trigger_is_high(&exchange.1);
            let last = exchanged.last();
            let fell = exchanged.windows(2).rfind(|two| high(&two[0]) && !high(&two[1])).map(|two| &two[1]);
            for (part, of) in [("", last), (".at_stop", fell)] {
                for (n, (name, _)) in INPUTS.iter().chain(&BLOCKS).enumerate() {
                    let read = rig.reading(&format!("{name}{part}"));
                    prop_assert_eq!(read.fresh_at, of.map(|(at, _)| *at), "{}{} is fresh of, in period {}", name, part, period);
                    let value = match of {
                        Some((_, sent)) => declared.reads(sent)[n],
                        None if n < INPUTS.len() => continue,
                        None => Value::SafetyBlock(status(0, 0)),
                    };
                    prop_assert_eq!(read.value, value, "{}{} in period {}", name, part, period);
                }
            }
            let stopped = last.is_some_and(|last| !high(last));
            prop_assert_eq!(digital(&rig, STOP), stopped, "{} in period {}", STOP, period);
        }
    }

```

## Faults

33 deliberate faults, one at a time. "Old" is how many of the replaced suite's tests fail, "property" which of the new
ones does, "stay" how many tests that stayed fail as well.

| Fault | Old | Property | Stay |
|---|---|---|---|
| ek: stop latched on every low exchange | 5 | signals |  |
| ek: a low trigger from the start counts as a fall | 2 | signals |  |
| ek: latches as the trigger rises | 6 | signals |  |
| ek: only the first stop is latched | 1 | signals |  |
| ek: trigger read from channel 0 | 1 | signals |  |
| ek: trigger's active_low ignored | 1 | signals |  |
| ek: latched input not inverted | 1 | signals |  |
| ek: stop condition never cleared | 5 | signals |  |
| ek: stop condition raised only at the fall | 2 | signals |  |
| ek: latched block follows the block | 4 | signals |  |
| ek: latched input follows the input | 1 | signals |  |
| ek: diagnosis read as 8 bits | 1 | signals |  |
| ek: padding does not shift what follows | 2 | outputs, signals |  |
| ek: bits read from the byte's start | 2 | signals |  |
| ek: an output is never switched off | 1 | outputs |  |
| ek: switching one output off switches all off | 1 | outputs |  |
| ek: outputs written at bit 0 | 2 | outputs |  |
| ek: standard inputs cut at 32 bits | 2 | signals | 1 |
| io: out of operation keeps the measurement | 2 | ports |  |
| io: decodes out of operation too | none | no |  |
| io: a level is set out of operation | 2 | ports |  |
| io: a control signal stays fresh out of operation | 1 | ports |  |
| io: a side stays raised out of operation | 1 | ports |  |
| io: a side is never cleared in operation | 2 | ports |  |
| io: out of operation is not cleared | 2 | ports |  |
| io: status of the first port for all | 5 | ports | 1 |
| io: COMSTOP counts as in operation | 8 | ports | 1 |
| io: errors of the status byte ignored | none | no |  |
| io: a control signal goes to every port | 1 | ports |  |
| io: a control signal cannot be switched off | 1 | ports |  |
| io: the identity is not told to the port | 20 | ports | 7 |
| io: settings written to the ports in a row | 2 | ports |  |
| io: a measurement goes to the sensor's last value | 3 | ports |  |

- Every fault the old tests find, the new ones find: 31 of 33. Two are found by neither:
  - "decodes out of operation too" changes nothing a client can see: the next exchange in operation decodes anew.
  - "errors of the status byte ignored" is a real hole, see below.
- Six of the faults run 6 times each with other random histories: always found, within the first 3 of 256 cases.
- Flakiness: 10 of 10 runs pass; 0.7 to 1.1 s for the ports, 0.6 to 0.8 s for the EK1960.
- Checks that went: the device named on an identity mismatch's condition, and that a level is reported as an event only
  once per stop. The properties read the level every period instead.
- Also in the properties: no period allocates. That replaces the two EL6224 and the one EK1960 allocation tests.
- A failure prints the shortest history, the signal and the period. The ports' history takes 3 to 12 lines per step.
- `proptest` is a new test dependency of this crate; the workspace already has it.

## Found in the draft

- `crates/ethercat-devices-beckhoff/src/el6224.rs:376-378`: the rule that the *whole* status byte must read "operate" has
  no test. Ignoring the invalid-data bit and the error bits passes everything, and `SimEl6224` cannot send such a byte. A port
  that reports invalid data would then read as a distance. Urgency: medium, add a way to set the status and a row to the table.
- `crates/polymx-machine/src/light_lift.rs` (`reading`): by reading, only a few of the 36 pairs of light states are
  tested, so the order of "furthest from ready" is not. Urgency: low; the table above would hold it.
- `crates/ethercat-devices-iolink/src/smart_sensor_sim.rs:124`: the simulated sensor lays out its data with the driver's own
  `shape()`, though its comment says it is written from the profile. Urgency: low, as long as the exact octet tests stay.
