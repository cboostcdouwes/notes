# Combined tests of the area `cycle`

Built in `props-cycle`: four systems. 45 tests became 4 (41 fewer), 3012 -> 2671 lines in the four files, 8909 -> 8715 words.
So the gain is in the number of rules to compare by hand, hardly in text. No code outside the tests changed.
All tests of machine-file, port and testkit pass; realtime was only run before the change (none of its files differ).

## Groups

Lines are those of the replaced tests only; "after" of what is not built, and "~", is an estimate from reading.

| System | Properties | Replaces | Stays, and why | Lines | Lost | Verdict |
|---|---|---|---|---|---|---|
| **1. Control of the machine** (built) | After every period, whatever happened: in control only with a whole exchange within the limit and no block asking; at each loss every output is at its start value once, already in that exchange; a command to a device is applied by the next whole exchange or refused, with the cause; virtual signals and functions go on; each loss is counted with cause and time; inputs age. | `control_lost`: 13 scenarios and the old property; `cycle`: 8 (applied once acknowledged, waits, failed exchange, device off the ring, others keep outputs, failed count, never fresh, condition fresh); `ring_set_up_again`: 4 (start values, function's set, virtual signal, time gone) | Terminal that lets go by itself (hardware protection); wrong ring; the 3 limits of the start | 568 -> 354 | 25 sentences became one test plus the rule named in each assertion; see "Lost" | **do** |
| **2. A group of commands** (built) | A command is rejected if an earlier one of its group was, whatever came of any other. Every pattern of two submissions of 1..3. | 4 in `cycle` | - | 49 -> 43 | nothing | **do** |
| **3. The clamp's interlock and guard** (built) | Never both valves on; the hold is applied only on a closed clamp, refuses the valves until released, and the refusal names the block. | 6 in `cycle` | The two blocks read from a file (`function_blocks`) | 98 -> 85 | An example of how a client uses the guard; "release changes no output" is checked on the readings, no longer on the wire | **do** |
| **4. The port's queues** (built) | A submission is taken whole or refused; a cycle takes all that is queued or, without room for the outcomes, none; every outcome arrives; a change that does not is counted; an update has the events reported before it and no later ones. | 8 in `channels` and its old property | Torn state (threads), end of the cycle (threads), full mailbox | file 287 -> 245 | small examples to read first | **do** |
| 5. The `fallback` block | Alive while the heartbeat changed within the quiet time; while quiet each listed output has its fallback or is held, and commands to it are refused by the block; a toggle gives commands back and changes nothing. | 11 of the 14 on clamp scenarios in `function_blocks` | Fallback outside limits, scaled value, what stops the start | ~130 -> ~85 | - | **do next**: small model (one counter, three outputs) |
| 6. The cycle's own times | Each time is told for its period, its longest for a second. | 10 in `cycle` | The one on the computer's clock | ~170 -> ~70 | - | **do**: a table over four times; `tests-cycle` has it |
| 7. What stops a start | Row: change to the clamp, name the problem must hold. | ~25 in `cycle`, `mechanics`, `function_blocks` | "every problem at once" (2) | ~230 -> ~130 | with a loop the rows after a failing one; `tests-cycle`'s macro keeps a named test per row | **do**, after the change to limits |
| 8. A written value from command to output | For every kind and conversion: applied and on the wire, or refused with the reason and nothing changed; same for a client and a function. | ~16 in `cycle` and `mechanics` | Start value of a converted output; description of limits | ~260 -> ~120 | - | **maybe**, only once the limits are settled; the model needs its own arithmetic, so use a table of value -> counts |
| 9. SDO transfers of a device | One at a time; each is answered with bytes, abort code, "too long" or a bus error. | 6 in `device_sdo` | Set-up in between, thread, allocation | ~70 -> ~60 | clear short examples | **don't** |
| 10. When the ring is set up again | - | - | all 17 left: each names a way a ring fails; the rule is about seconds, so a random history would run thousands of periods per event | 377 | | **don't** |
| 11. Undeclared devices, wrong ring | Ring x allowed -> differences, in control or not | 5 in `cycle` | | ~110 -> ~70 | | maybe |
| 12. `runtime`, `priority`, `ethercrab`, pacer, `simulated_ring`, `machine_tables`, `no_alloc`, `analog_input` | - | - | wall clock, the kernel's text, file keys: separate facts, no common state | | | **don't** |
| 13. `scale`, `axis` conversions | the rounding is already three properties | - | the examples hold exact values | | | **don't** |
| 14. Functions and sequences in a period | order, last set wins, refusals | 3 of order -> 1 | each other one needs its own Rust function | | | don't, beyond what `tests-cycle` did |

## 1. Control of the machine, as built

`crates/ethercat-machine-file/tests/control_lost.rs`: 552 -> 466 lines, 19 -> 6 tests, 5.6 s -> 2 to 4 s.
A random history of up to 24 steps: frames lost, a device missing, a late server (lengths often around the limit), a lost supply up to the new set-up, each with commands to three sorts of output, two blocks that ask for the start state and one that sets the lamp.

```rust
// -- its rules --

#[derive(Debug, Clone, Copy)]
enum Command {
    /// The output of this place in [`OUTPUTS`].
    Output(usize, Value),
    /// The block of this place in [`ASK`].
    Ask(usize, bool),
    SetLamp,
}

/// What must hold after every period, from what came of its exchange and what was commanded.
struct Rules {
    /// The blocks of [`ASK`], as a refusal names them.
    blocks: [NotReached; 2],
    period: u64,
    /// Since the last whole exchange; `None` before the first.
    without_exchange: Option<u32>,
    exchanged: Result<(), NotReached>,
    failed_exchanges: i32,
    last_whole: Option<u64>,
    /// Why there is no control: no whole exchange for too long, which counts first, and a block
    /// that asked in the period before.
    no_exchange: Option<NotReached>,
    asked: Option<NotReached>,
    loss: Option<ControlLoss>,
    outputs: [Value; 3],
    /// What the period's exchange carried.
    carried: [Value; 3],
    asks: [bool; 2],
    /// Commands to outputs that no whole exchange has carried yet.
    waiting: Vec<CommandId>,
    outcomes: HashMap<CommandId, (Outcome, u64)>,
}

impl Rules {
    fn new(rig: &Rig) -> Rules {
        Rules {
            blocks: ASK.map(|name| NotReached::AskedFor(rig.function(name))),
            period: 0,
            without_exchange: None,
            exchanged: Ok(()),
            failed_exchanges: 0,
            last_whole: None,
            no_exchange: Some(NotReached::NoExchangeYet),
            asked: None,
            loss: None,
            outputs: AT_THE_START,
            carried: AT_THE_START,
            asks: [false; 2],
            waiting: Vec::new(),
            outcomes: HashMap::new(),
        }
    }

    fn not_in_control(&self) -> Option<NotReached> {
        self.no_exchange.or(self.asked)
    }

    /// One period, `late` periods after its time.
    fn period(&mut self, late: u32, exchange: Exchange, commands: &[(CommandId, Command)]) {
        self.period += 1;
        self.look_at_control(1 + late);

        if exchange == Exchange::WholeAfterASetUp {
            self.outputs = AT_THE_START;
        }
        self.carried = self.outputs;
        self.exchanged = exchange.result();
        match self.exchanged {
            Ok(()) => {
                self.without_exchange = Some(0);
                self.last_whole = Some(self.period);
                self.answer_waiting(Outcome::Applied);
            }
            Err(_) => self.failed_exchanges += 1,
        }

        let refuses = self.not_in_control().or(self.exchanged.err());
        for &(id, command) in commands {
            let outcome = match (command, refuses) {
                (Command::Output(..), Some(why)) => Outcome::Rejected(Reason::DevicesNotReached(why)),
                (Command::Output(output, value), None) => {
                    self.outputs[output] = value;
                    self.waiting.push(id);
                    continue;
                }
                (Command::Ask(block, level), _) => {
                    self.asks[block] = level;
                    Outcome::Applied
                }
                (Command::SetLamp, _) => Outcome::Applied,
            };
            self.outcomes.insert(id, (outcome, self.period));
        }
        if commands.iter().any(|(_, command)| matches!(command, Command::SetLamp)) {
            self.outputs[0] = ON;
        }
    }

    /// When one of the two reasons begins, it is a loss of control: the outputs go to their start
    /// values, once, and what waits for an exchange is refused.
    fn look_at_control(&mut self, passed: u32) {
        let before = [self.no_exchange, self.asked];
        self.without_exchange = self.without_exchange.map(|periods| periods + passed);
        let too_long = self.without_exchange.is_none_or(|periods| periods >= LIMIT);
        let cause = before[0].or(self.exchanged.err()).unwrap_or(NotReached::ServerLate);
        self.no_exchange = too_long.then_some(cause);
        self.asked = self.asks.iter().position(|asks| *asks).map(|block| self.blocks[block]);

        let now = [self.no_exchange, self.asked];
        if let Some(cause) = (0..2).find_map(|reason| now[reason].filter(|_| before[reason].is_none())) {
            let count = self.loss.map_or(0, |loss| loss.count) + 1;
            let lasted = self.without_exchange.unwrap_or(0) * MS;
            self.loss = Some(ControlLoss { count, cause, lasted, over: false });
            self.outputs = AT_THE_START;
            self.answer_waiting(Outcome::Rejected(Reason::DevicesNotReached(self.not_in_control().unwrap())));
        } else if let Some(loss) = self.loss.as_mut().filter(|loss| !loss.over) {
            loss.lasted += passed * MS;
            loss.over = now == [None, None];
        }
    }

    fn answer_waiting(&mut self, outcome: Outcome) {
        let period = self.period;
        self.outcomes.extend(self.waiting.drain(..).map(|id| (id, (outcome, period))));
    }
}
```

What is compared after every period:

```rust
    /// The machine after a period is as the rules have it.
    fn is_as_ruled(&mut self, late: u32, exchange: Exchange) -> Result<(), TestCaseError> {
        let (rig, rules) = (&self.rig, &mut self.rules);
        rules.period(late, exchange, &std::mem::take(&mut self.given));
        let period = rules.period;
        let value = |name: &str| rig.reading(name).value;
        let level = Value::Digital;

        let in_control = level(rules.not_in_control().is_none());
        prop_assert_eq!(value(IN_CONTROL), in_control, "in control, in period {}", period);
        prop_assert_eq!(value(SEEN), in_control, "in control as a block reads it, in period {}", period);
        prop_assert_eq!(&rig.outcomes, &rules.outcomes, "outcomes with their periods, in period {}", period);
        prop_assert_eq!(OUTPUTS.map(value), rules.outputs, "outputs as shown, in period {}", period);
        prop_assert_eq!(ASK.map(value), rules.asks.map(level), "virtual signals, in period {}", period);
        prop_assert_eq!(rig.state.as_ref().unwrap().control_loss, rules.loss, "loss told, in period {}", period);

        let failed = rig.reading(EXCHANGE_FAILED);
        let expected = (level(rules.exchanged.is_err()), Some(period));
        prop_assert_eq!((failed.value, failed.fresh_at), expected, "exchange failed, in period {}", period);
        let failures = Value::Number(rules.failed_exchanges);
        prop_assert_eq!(value(FAILED_EXCHANGES), failures, "failed exchanges, in period {}", period);
        prop_assert_eq!(rig.reading("Closed").fresh_at, rules.last_whole, "age of an input, in period {}", period);

        let (lamp, light) = on_the_wire(rules.carried);
        if !matches!(exchange, Exchange::NoFrame | Exchange::SetUpMissing) {
            prop_assert_eq!(rig.sim.outputs(EL2008), lamp, "lamp on the ring, in period {}", period);
        }
        if exchange.result().is_ok() {
            prop_assert_eq!(rig.sim.outputs(EL4002), light, "light and dimmer on the ring, in period {}", period);
        }
        Ok(())
    }
}
```

```rust
    /// Each time the commands given before the next period, and what happens then.
    #[test]
    fn whatever_happens_the_machine_is_controlled_as_its_rules_say(
        history in prop::collection::vec((prop::collection::vec(commands(), 0..3), happens()), 1..25)
    ) {
        let rig = Rig::new(machine());
        let mut machine = Checked { rules: Rules::new(&rig), rig, given: Vec::new() };
        let set_ups = 1 + history.iter().filter(|(_, happens)| matches!(happens, Happens::LostSupply { .. })).count();
        for (commands, happens) in history {
            commands.into_iter().for_each(|command| machine.command(command));
            machine.happens(happens)?;
        }
        // In control from the second period after the blocks stopped asking.
        machine.command(Command::Ask(0, false));
        machine.command(Command::Ask(1, false));
        (0..3).try_for_each(|_| machine.period(0, Exchange::Whole))?;
        prop_assert!(machine.rules.not_in_control().is_none() && machine.rules.waiting.is_empty());
        prop_assert_eq!(machine.rig.sim.set_ups(), set_ups as u64, "set-ups of the ring");
    }
```

A failure (fault "control is lost one period later"), shortened by proptest:
```
left: `Digital(true)`, right: `Digital(false)`: in control, in period 51
minimal failing input: history = [([], Periods(1, Whole)), ([], Periods(47, NoFrame)), ([], Periods(2, NoFrame))]
```
(proptest prints it over 23 lines.)

**Is the model simpler than the code?** Yes for commands, outputs and ages. `Rules::look_at_control` is close to the cycle's own `look_at_control`; two thirds of it is the count and time of a loss. If that is too much, keep `each_loss_of_control_is_counted...` as a scenario and drop `loss` from the model.

**Lost:**
- The old property let new disturbances start while the ring was being set up again; now one ends first, and only a command falls in between. `while_frames_come_and_go...` and `a_device_that_goes_again...` still cover that in single cases.
- That `bus.in_control`, `bus.exchange_failed` and `bus.failed_exchanges` make change events is no longer asserted by name; the general test of change events stays.
- The coupler (position 0) no longer loses its supply in the history.

## 3. The clamp, as built (`cycle.rs`)

```rust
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

    fn take(&mut self, command: Clamps) {
        match command {
            Clamps::Valve(valve, level) => self.valves[valve] = level,
            Clamps::Hold(on) => self.held = on,
        }
    }
}
```

The code of 2 is `cycle.rs`, `a_command_is_rejected_when_an_earlier_one_...`; of 4 `channels.rs`, `Queues`.

## Faults

One at a time in the code under test. "old" is how many of the tests before the change fail in the changed files. "new" is which property fails.

| Fault | old | new |
|---|---|---|
| control is lost one period later | 2 | control |
| outputs keep their values at a loss | 9 | control (and 3 that stay) |
| the start values go out one exchange later | 5 | control (and 1 that stay) |
| a waiting command is not refused at a loss | 3 | control |
| a late server is told as a ring without frames | 3 | control |
| a missing device is told as a ring without frames | 5 | control (and 2 that stay) |
| a block that goes on asking begins a loss every period | 2 | control |
| a block that asks during a loss begins none | **0** | control |
| a loss of exchanges while a block asks begins none | 1 | control |
| a loss lasts from when it is found | 2 | control |
| a loss is over when exchanges are whole, though a block asks | 1 | control |
| commands are taken in a period whose exchange failed | 2 | control |
| an exchange that lacks a device carries commands and inputs | 22 | control (and 15 that stay) |
| only an exchange without a frame counts as failed | 2 | control |
| the start counts as a loss | 3 | control |
| in control before the first whole exchange | 2 | control (and 1 that stay) |
| a block asks for ever | 2 | control |
| a refusal names the last block that asked | 1 | control |
| commands are taken while a block asks | 2 | control |
| at a loss a value is held to its limits | 1 | control |
| after a set-up outputs show what they had | 1 | control |
| a set-up of the ring resets virtual signals | 1 | control |
| a virtual signal is refused without control | 9 | control (and 5 that stay) |
| a rejection stops every later command | 6 | control, group, clamp (and 4 that stay) |
| a rejection stops nothing | 1 | group |
| the second of a group does not follow | 1 | group |
| a valve that is on refuses to be switched on again | **0** | clamp |
| the interlock refuses nothing | 1 | clamp (and 1 that stay) |
| a guard is released that is not held | 1 | clamp |
| a guard needs one of its conditions | 1 | clamp |
| a held guard refuses only switching on | 2 | clamp (and 1 that stay) |
| a held guard is not released | 1 | clamp |
| a submission that does not fit is queued in part | 2 | queues |
| the second of a group does not follow, seen at the queue | 1 | queues |
| a command given alone follows | 1 | queues |
| commands are taken into places kept for outcomes | **0** | queues |
| a cycle takes as many commands as there are places | 1 | queues |
| a change takes a place kept for an outcome | 1 | queues |
| a lost change is not counted | 2 | queues |
| lost changes are told again | **0** | queues |
| a cycle gets commands given after it took its own | 2 | queues |
| an update gives events reported after it | 1 | queues |
| an update keeps one event back | 5 | queues |

43 faults: the old tests find 39, the new ones all 43. The four the old ones miss are marked. No miss of the new tests was seen.
One more ("a group that is rejected later stops only the next") turned out to change nothing and is left out.
The 11 subtlest faults of 1 and 3 were tried three more times with other random histories: found 33 of 33.
Flakiness: `control_lost` and `cycle` 12 of 12 runs pass, `channels` 10 of 10. The seeds are random, as in the draft's own property; no persistence files.
I chose the faults myself, knowing both sets of tests; `tests-tools` has the unbiased mutants and was not run here.

## Found in the draft

Lines are of the draft's files. Nothing was fixed.

- `ethercat-realtime/src/cycle/mod.rs:278`: a block that starts to ask while the ring is already silent begins a second loss: the count goes up, the cause becomes the block although refusals still say "no frame", and the first loss is never told as over. The log then has two "lost" lines and one "back". The documentation of `ControlLoss` ("a time in which the machine was held") reads as one. No test of the draft said either; the new property fixes today's behaviour. **Decide which is meant before taking it over**; urgency low.
- `ethercat-machine-file/tests/cycle.rs:492` and `:736`: the same test twice (missed periods). Urgency low.
- `ethercat-machine-file/tests/function_blocks.rs:354` repeats `:216` (a refusal names the block). Urgency low.
- `ethercat-port/tests/channels.rs`, the property at the end, runs with proptest's default: a failure writes a `.proptest-regressions` file into the source tree (seen here). The properties in `conversion/scale.rs` and `conversion/axis.rs` have the default too. Urgency low.
