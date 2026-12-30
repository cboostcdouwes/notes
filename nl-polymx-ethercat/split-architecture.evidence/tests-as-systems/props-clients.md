# Clients: tests combined into systems with properties

Copy: `props-clients`. Built: A (follows), B (calls) and C (names on the wire). Changed files:
`ethercat-frontend/{Cargo.toml, src/pump.rs, src/pump/histories.rs (new), tests/*}`, `ethercat-grpc/src/convert.rs`.
Both crates' tests pass (104). The panel, server, polymx and Python tests were read, not run.

## Groups

"Before" is the test bodies replaced, without their harnesses.

| | System | Properties | Replaces | Stays, why | Lines | Lost | Verdict |
|---|---|---|---|---|---|---|---|
| A | What a follower is told | The present reading of each target it asked for. Then every reported change, or with a time only the state when that time is over. Once, in order. Nothing after it left too many unread. No client changes what another is told. | 14: in `delivery` `following_starts..`, `readings_asked_for_together..`, `a_client_is_told_nothing..`, `with_a_time_between..`, `a_follow_that_is_not_read..`; in `port_events` `several_changes..`, `a_follower_is_told_when..`, `a_change_that_is_told_late..`, `a_new_follower..`, `a_follow_from_the_first..`, `a_follower_of_every_change..`, `a_follow_that_is_dropped..`, `targets_followed_together..`; in `abstraction` `a_position_that_moves..` (the one that hung) | `once_the_pump_ended_on_a_mistake..`: needs the real thread | 234 -> 205 | A failure prints a history, not a rule's name | **do** |
| B | What comes of a call's commands | The cycle gets exactly what was given, in order, a call's commands as one group. Each call has one answer, of its own commands. A wait for room has one limit. A refused call leaves nothing behind. Leaving takes nothing back. | 19: 9 of `delivery`, 9 of `port_events`, `a_rejection_of_what_an_abstractions_command_became..` | `commands_given_together_reach_the_ring..` (the ring's side) | 264 -> 260 | The model is not much simpler than the pump. 19 named rules become one long test | **maybe** |
| C | Every enum value on the wire | Each value of the port's lists has its own name in the interface | `every_value_of_the_ports_lists_has_a_counterpart..`, which was too weak | Safety block numbers, malformed messages, unknown blocks: one exact rule each | 34 -> 60 | nothing | **do** |
| D | The four debugging calls (objects, registers) in `calls.rs` | Table of 4 calls x {not for debugging, no version, other version, device not there}: the answer, and nothing written | 6 tests | Read-back, the abort code, the EEPROM registers (a protection), "holds no thread" | ~65 -> ~40 | little | **do**, not built |
| E | Follow, rate, slow reader, groups again over gRPC | - | `a_follow_with_a_least_time..` could check only that milliseconds arrive as such | One test per translation: status codes, place, the end of a follow | ~0 | - | **don't** combine; they test the transport |
| F | The panel's pages: rate, toggling, streams | A page's number works only while its stream is open: `/rate`, `/here`, `/stand_in` | 2 (`a_rate_is_not_set..`, `a_level_is_not_toggled..`); adds `/here` | The rest is one scenario per rule | 18 -> 15 | nothing | **maybe** |
| G | Sessions of 0.0.5 (7 unit tests) | - | - | All. The time is passed in, they are short, and a model would be the code again | - | - | **don't** |
| H | 0.0.5's calls (`interface_of_0_0_5.rs`) | - | - | All. They are a contract with existing clients, to check line by line. The refusals are tables already | - | - | **don't** |
| I | `display_groups.rs` (15) | Nearest group above, else the device's, else none | up to 9, as one table of target x groups given | Function block signals, circles, the cycle's own | ~90 -> ~50 | nine good names | **maybe** |
| J | Server: changes and losses in the log, arguments | - | - | All: each fixes one line for the operator, or ends a process | - | - | **don't** |
| K | Python client | - | - | All: they test Python's own types and errors, against a real server | - | - | **don't** |

Front end in total: 33 tests became 2. Test lines 1209 -> 1025, code +19.

**Recommendation:** take A and C. For B, the gain in lines is nothing and in complexity doubtful. The other way is to keep its 19 names
and run them on A's stepped rig. Decide after reading B's model.

## What made it possible: the pump one update at a time

`Pump::run` is now a loop over `Pump::update`, and `start` is `prepared` plus the thread. There is no change in behaviour.
A test calls `update` itself, so A and B have no thread and no wall clock. B holds tokio's clock (`test-util`, tests only).

## Property A as it is (rig, generator and `Following::reads` left out)

```rust
impl Following {
    fn told(&mut self, told: Told) {
        self.fell_behind |= self.unread.len() == UNREAD;
        if !self.fell_behind {
            self.unread.push(told);
            self.last.insert(told.target, told);
        }
    }

    /// The first readings: every target asked for, as it was in this state.
    fn starts_from(&mut self, period: u64, readings: &[Reading]) {
        for target in self.targets.clone().into_iter().filter(|target| *target != NOBODYS) {
            self.told(Told { target, reading: reading_of(target, readings), period });
        }
    }

    /// A reading it is told if it follows the target and was told something else last.
    fn told_if_new(&mut self, now: Told) {
        let Some(last) = self.last.get(&now.target) else { return };
        let known = |told: &Told| told.reading.fresh_at.is_some();
        if last.reading.value != now.reading.value || known(last) != known(&now) {
            self.told(now);
        }
    }
}

    /// Every client is told the present reading of each target it asked for, and from then on:
    /// - of every change where it asked for no time between readings, each reported change, one
    ///   by one, also those that came and went between two updates;
    /// - with a time, only how things are at an update, when that time is over;
    /// - in both cases what differs from what it was told last, once, in the order it came, and
    ///   what no change was reported of from the state;
    /// - nothing once it left too many unread, which it learns after those.
    ///
    /// No client's rate, silence or leaving changes what another is told.
    #[test]
    fn a_client_is_told_the_present_readings_and_then_once_whatever_differs_as_often_as_it_asked(
        history in prop::collection::vec(to_followers(), 1..40)
    ) {
        let mut rig = Rig::new(1, ClientLimits::default().unread(UNREAD));
        let mut clients: Vec<Following> = Vec::new();
        let mut asked: Vec<Following> = Vec::new();
        let mut period = 0;
        let mut readings = [Reading { value: Value::Number(0), fresh_at: None }; MACHINES as usize];
        for happens in history {
            match happens {
                ToFollowers::Follows(targets, at_most_every) => {
                    let at_most_every = Duration::from_millis(at_most_every);
                    let followed = rig.clients.follow(&targets, at_most_every);
                    let (last, unread) = (BTreeMap::new(), Vec::new());
                    asked.push(Following { followed, targets, at_most_every, last, unread, fell_behind: false });
                }
                ToFollowers::Reads(_) | ToFollowers::Leaves(_) if clients.is_empty() => {}
                ToFollowers::Reads(client) => client.get_mut(&mut clients).reads(false)?,
                ToFollowers::Leaves(client) => drop(clients.swap_remove(client.index(clients.len()))),
                ToFollowers::Pass(periods) => {
                    let (before, readings_before) = (period, readings);
                    let mut changes = Vec::new();
                    for CyclesPeriod { changes: made, exchanged } in periods {
                        period += 1;
                        for Change { target, value, reported } in made {
                            let value = Value::Number(value);
                            readings[usize::from(target)].value = value;
                            if reported {
                                rig.cycle().changed(target, value, period);
                                changes.push((target, value, period));
                            }
                        }
                        if exchanged {
                            readings.iter_mut().for_each(|reading| reading.fresh_at = Some(period));
                        }
                    }
                    rig.publish(period, &readings);

                    // Who wants every change starts from the state it asked in, so that it is told
                    // those that came after; before the first state there is none to start from.
                    let (after_these, with_these): (Vec<_>, Vec<_>) =
                        asked.drain(..).partition(|client| !client.every_change() || before == 0);
                    for mut client in with_these {
                        client.starts_from(before, &readings_before);
                        clients.push(client);
                    }
                    for (target, value, period) in changes {
                        // As fresh as its target is, and no fresher than the period it came in.
                        let fresh_at = readings[usize::from(target)].fresh_at.map(|fresh_at| fresh_at.min(period));
                        let change = Told { target, reading: Reading { value, fresh_at }, period };
                        let told = clients.iter_mut().filter(|client| client.every_change());
                        told.for_each(|client| client.told_if_new(change));
                    }
                    for mut client in after_these {
                        client.starts_from(period, &readings);
                        clients.push(client);
                    }
                    for client in &mut clients {
                        for (target, last) in client.last.clone() {
                            let since = PERIOD * (period - last.period) as u32;
                            if last.period < period && since >= client.at_most_every {
                                let reading = reading_of(target, &readings);
                                client.told_if_new(Told { target, reading, period });
                            }
                        }
                    }
                    let followed = clients.iter().filter(|client| !client.fell_behind).count();
                    prop_assert_eq!(rig.pump.as_ref().unwrap().followers.len(), followed, "follows the pump keeps");
                    let all: Vec<TargetId> = (0..=NOBODYS).collect();
                    let read = |target: &TargetId| (*target != NOBODYS).then(|| reading_of(*target, &readings));
                    prop_assert_eq!(rig.clients.readings(&all), (period, all.iter().map(read).collect()));
                }
            }
        }
        rig.realtime_part_ends();
        prop_assert!(asked_once(pin!(rig.clients.ended())).is_ready());
        for mut client in clients.into_iter().chain(asked) {
            client.reads(true)?;
        }
    }
}
```

Property B is in the same file, from "what comes of a client's commands".

## Faults

40 faults in `pump.rs` and `client.rs`, one at a time. Old: `delivery`, `port_events`, `abstraction` of the draft. New: A, B and the tests that stay.
**Old finds 32, new finds 38. New misses nothing that old finds.** Only the front end's own tests ran, so gRPC tests may find some that old missed.

| Fault | Old | New |
|---|---|---|
| F1 changes from before the start are told | found | A |
| F2 a rated follower is told every change | found | A |
| F3 becoming known is not told | found | A |
| F4 a late change is as fresh as the state | found | A |
| F5 every follow starts from the new state | found | A |
| F6 a follow starts before the first state | found | A |
| F7 the rate is off by one period | found | A |
| F8 the rate is ignored | found | A |
| F9 a dropped follow goes on | found | A |
| F10 "fell behind" is not said | found | A |
| F11 a full mail loses readings and goes on | found | A |
| F12 followed targets not sorted | found | A |
| F13 a target named twice is kept twice | found | A |
| F14 who asked is read after the changes | **missed** | A |
| F15 who asked is read before the wait for the cycle | **missed** | **missed** |
| F16 what was told last is not kept | found | A |
| F17 the time apart is rounded down | **missed** | A |
| F18 one unread more than the limit | found | A |
| F19 only the state is told, no change | found | A |
| F20 only changes are told, not the state | found | A |
| C1 the place is always the first command's | found | B |
| C2 an abstraction's place is its part's | found | B |
| C3 the last rejection is told, not the first | found | B |
| C4 answered at the first outcome | found | B |
| C5 an outcome goes to the oldest call | found | B |
| C6 a command that becomes no commands gets no answer | found | B |
| C7 the place of an unknown target is 0 | found | B |
| C8 a too large group waits | found | B |
| C9 the wait for room has no end | found | B |
| C10 the wait starts again each period | found | B, after a change |
| C11 the end does not wake who waits | found | B |
| C12 the end leaves calls unanswered | found | B |
| C13 commands are taken after the end | found | B |
| C14 who waits is woken before the front end's own commands | **missed** | **missed** |
| C15 own commands that find no room are lost | **missed** | B, after a change |
| C16 ids of a group are used again | **missed** | B |
| C17 taken back although all were applied | found | B |
| C18 the answer has the update's period, not the outcome's | **missed** | B, after a change |
| C19 a group is given as single commands | **missed** | B |
| C20 room is never told | found | B |

- B first missed C10, C15 and C18: its histories had no period without a take, and no late look of the pump. I added both, then
  ran all 40 again on the final tests. So 35 of 40 were found without help.
- F15 and C14 are races between threads inside one update. A stepped test cannot see them, and the old threaded tests did not either.
- Histories are random in every run, 1000 per property. C10, C15, C16, C18, F1 and F13 were found in 5 of 5 further runs.
- Flakiness: 10 of 10 runs pass, 0.65 to 0.93 s. All 47 runs that started, at once on the 12 cores, pass too.
- A failure prints what the client read, what it was to be told, and the shortest history (F3: two periods).

**C, wire:** nine wrong translations in `convert.rs`, such as `ServerLate` sent as `NoFrame`. The draft's gRPC tests report **none**: eight pass,
and `Moving` sent as `Homing` hangs the run. The new test finds nine of nine.

## Tests on the wall clock

- Now stepped: everything in A and B, with the two queue-wait tests and the position test that hung.
- Could be stepped with a hand-fed port, as `machine_changes.rs` does: in `calls.rs` the least time, the slow reader and the caller that leaves;
  the lines of `machine_changes.rs` and `control_losses.rs` themselves, if `prepared` and `update` are offered to other crates' tests.
- Could run on tokio's paused clock: the panel's toggling and silence, once `pages.rs` uses tokio's `Instant` instead of `std`'s, and its gRPC goes over memory instead of a socket.
- Must stay: serving that ends in time, processes, "holds no thread", 0.0.5's diagnostics limits.
- Most sensitive to load, by reading: `a_page_is_told_a_target_no_more_often..` (counts within 900 ms), `a_level_goes_on_toggling_while..`,
  `a_caller_that_leaves_before..` (answer within 10 ms of a 30 ms period), `a_command_under_way_when_serving..` (the same), `a_read_that_takes_too_long..`,
  and 0.0.5's sessions kept by a 20 ms heartbeat.

## Wrong or weak in the draft (not fixed there)

| Where | Reason | Urgency |
|---|---|---|
| `ethercat-grpc/src/convert.rs:341` | The test says "a counterpart of its own" but checks only "not unspecified". A wrong state, refusal or quantity on the wire passes the gRPC tests. The code itself is right today: C passes on it. | high, small fix (C) |
| `ethercat-grpc/tests/calls.rs`, `shows` | Waits without a deadline, so a fault hangs the run instead of failing it. | medium |
| `ethercat-frontend/src/pump.rs:430` | That who asked is read after the wait and before the changes is protected by a comment only (F15). The same for own commands before waking who waits (`:448`, C14). | medium: be careful when changing it |
| `ethercat-frontend/src/pump.rs:341` with `client.rs:28` | The first readings count as unread. A follow of more than 1024 targets ends as "fell behind" at once, whatever the client does. | low until a machine is that large; say so in `follow`'s comment |
| `ethercat-frontend/src/client.rs`, `give` | A small call takes room before a larger group that waits longer, so a group can end as "queue full" while others get in. | low; not stated |
| `python-client/build/` | An old build of the client that differs from `src`. | low; delete if it is tracked |
