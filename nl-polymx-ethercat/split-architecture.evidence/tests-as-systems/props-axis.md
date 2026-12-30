# Combined tests of the area `axis`

Built in `props-axis`: the axis as one state machine, the same rules on both drives.
66 scenario tests became one table, one model of 40 lines and 3 rules (6 tests: 3 on each drive).
Lines 6096 -> 5876. **Words went up a little, 22918 -> 23191**: the gain is that the states are in one place, not less text.
All 30 + 64 + 166 + 2 tests of ethercat-devices-axis and the 43 of the testkit pass. No code outside the tests changed.

## Groups

"After" of what is not built, and "~", is an estimate from reading.

| Group | Properties | Replaces | Stays, and why | Lines | Lost | Verdict |
|---|---|---|---|---|---|---|
| **1. The axis as a state machine** (built) | (T) Every command in every situation is taken or refused with the reason in the table, and leaves the axis as the model says. (H) After any history the axis is what the model makes of it, stays so, and never moves or switches on by itself. (E) An enable the drive does not take is given up until the next one. | 66, listed below | Control words, the reset bit, failed exchanges, recorded homing and safe-torque-off incidents: they check what goes to the drive, or an exact period | 6096 -> 5876 (whole files) | see "What is lost" | **do** |
| 2. Moves during a move, loss of control, slow stop, disable + enable in one period | shared already in `axis_rules`, one test per drive | - | all | - | - | leave |
| 3. A move with speed changes (`move_profile`, 30 tests in `ix7nh.rs`) | Whatever is held, stopped or lost on the way, the axis goes at the speed of the last change it passed, ends at the target or is stopped, and no change is left for the next move. | ~12 | refused changes (each its own reason), the allocation test, passing two changes in a period | ~540 -> ~350 | the numbers of each example | **maybe**: fix defect 1 first; it belongs with the block, on a simulated axis, not with this drive |
| 4. Collision protection under a press (17 tests) | A command that moves the axis is taken only while the actuator is up; the actuator lowers only while the axis stands clear. Table: axis (clear, partly under, moving, position not known) x actuator x bypass. | ~9 | what stops the start (3), names of bypass and input | ~290 -> ~200 | a named test for each protection | **maybe**: hardware protection, so I would keep the names |
| 5. Configurations that stop the start (both drives) | Row: change to the file or setup, name the problem must hold. | ~25 | those that also check nothing was written | ~350 -> ~220 | with a loop, the rows after a failing one | **maybe**, together with the same group of `cycle` |
| 6. `axis_setup.rs` | Row: features the driver has, features used -> starts or not, commands taken. | ~7 of 20 | limits and settings | ~90 -> ~60 | - | maybe, small |
| 7. Mapping, encoder output, limit switches, homing numbers, modulo | - | - | exact objects and values for hardware | - | - | **don't** |
| 8. Unit tests in `axis.rs` | - | - | each is one handshake with exact periods, already on both models | - | - | **don't** |
| 9. `axis_reports.rs`, `move_by_a_distance.rs` | - | - | 9 separate facts, no common state | - | - | **don't** |

## 1. The axis as a state machine, as built

`crates/ethercat-testkit/src/axis_histories.rs`, 598 lines, new. About 40 lines on each drive say how its simulator is made to fault, lose power and so on.
A person checks two things: this table and this model.

```rust
/// What an axis answers in every situation. A `Disable` and a `Stop` it takes in all of them.
#[rustfmt::skip]
const ANSWERS: [(&str, [Answer; 7]); 16] = [
    //                               Enable              Home                Move                Speed, Torque       Hold                Resume              Reset
    ("off",                        [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)]),
    ("coming on",                  [TAKEN,              Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotEnabled),    Err(NotFaulted)]),
    ("not homed",                  [TAKEN,              TAKEN,              Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)]),
    ("homing failed",              [TAKEN,              TAKEN,              Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)]),
    ("homing",                     [TAKEN,              Err(Busy),          Err(NotHomed),      Err(NotHomed),      Err(NoMove),        Err(NotHomed),      Err(NotFaulted)]),
    ("homed",                      [TAKEN,              TAKEN,              TAKEN,              TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)]),
    ("homing again",               [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)]),
    ("moving",                     [TAKEN,              Err(Busy),          TAKEN,              Err(Busy),          TAKEN,              Err(NotHeld),       Err(NotFaulted)]),
    ("following",                  [TAKEN,              Err(Busy),          Err(Busy),          TAKEN,              Err(NoMove),        Err(NotHeld),       Err(NotFaulted)]),
    ("braking",                    [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          Err(NoMove),        Err(NotHeld),       Err(NotFaulted)]),
    ("braking for a hold",         [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          TAKEN,              Err(Busy),          Err(NotFaulted)]),
    ("held",                       [TAKEN,              Err(Busy),          Err(Busy),          Err(Busy),          TAKEN,              TAKEN,              Err(NotFaulted)]),
    ("braking to be switched off", [Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy),          Err(Busy)]),
    ("given up",                   [TAKEN,              TAKEN,              Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(NotFaulted)]),
    ("circuit open",               [Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(SafeTorqueOff), Err(NotFaulted)]),
    ("fault",                      [Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       Err(Faulted),       TAKEN]),
];
```

```rust
    /// After a step that happened, which for a command is one that was taken. A move goes to `end`.
    fn after(self, step: Step, keeps_reference: bool, end: i32) -> Expected {
        let stopped = Expected {
            doing: Doing::Standing,
            move_end: None,
            tells_move_end: true,
            referenced: self.referenced && self.doing != Doing::Homing,
            ..self
        };
        let off = Expected { powered: false, referenced: stopped.referenced && keeps_reference, ..stopped };
        match step {
            Given(Enable) => Expected { powered: true, power_lost: false, tells_move_end: false, ..self },
            Given(Disable) | ControlLost => off,
            Given(Home) => {
                Expected { doing: Doing::Homing, homing_failed: false, given_up: false, ..stopped }
            }
            Given(Move) => Expected { doing: Doing::Moving, move_end: Some(end), tells_move_end: true, ..self },
            Given(Speed | Torque) => Expected { doing: Doing::Following, ..stopped },
            Given(Hold) => Expected { doing: Doing::Held, ..self },
            Given(Resume) => Expected { doing: Doing::Moving, ..self },
            Given(Stop) => stopped,
            DriveBrakes => Expected { tells_move_end: false, ..stopped },
            Given(Reset) => Expected { fault: false, power_lost: false, ..self },
            NotTaken(_) => Expected { given_up: true, ..stopped },
            Arrives => Expected { doing: Doing::Standing, referenced: true, ..self },
            HomingFails => Expected { homing_failed: true, ..stopped },
            Fault => Expected { fault: true, referenced: false, ..off },
            PowerLost => Expected { power_lost: true, ..off },
            CircuitOpens => Expected { circuit_open: true, power_lost: self.power_lost || self.powered, ..off },
            CircuitCloses => Expected { circuit_open: false, ..self },
            MissedExchanges => self,
        }
    }
```

- (T) goes to each situation by a fixed path and gives each command. It is the same in every run.
- (H) tries 200 random histories of up to 12 steps for each drive, with new seeds each run and no seed files. A failure prints the shortest history found and the rule it breaks.
- Time: 2.3 to 2.8 s (ECOMODUL) and 1.6 to 2.3 s (iX7NH) for the three together. Ten runs without a failure, and one of 4000 histories for each drive.

### What is lost

- Conditions are compared as levels after the axis has settled. That each is reported exactly once is left to the fault tests that stay.
- That "at once" does not brake first is seen only by staying tests, not by the model.
- The states that pass by themselves (coming on, braking) are met in the table only, not in the random histories.
- A failing table row stops the test, so the rows after it are not shown.
- The test code has about 350 lines of machinery that must be understood once to change it.

## Faults

37 deliberate faults in `axis.rs` and `cycle/target.rs`, one at a time. The old tests find 32, the new rules 36, the new rules with the staying tests 37.
**The first run had one miss**: "a home does not clear a failed one", found by two replaced tests and by none of mine. I added the row "homing failed" to the table; that line shows the run after it. The other 36 were not run again after adding the row.
Eight faults were found by the random histories only. I ran those five more times: each was found every time, once on one drive instead of both.

"Old" is the number of failing old tests, in brackets how many of them were replaced. "Staying" is the number of failing tests that were not replaced.

| Fault | Old | New rules | Staying |
|---|---|---|---|
| no fault refusal before a motion | 1 (0) | T both, H both | 1 |
| an open circuit is not named | 1 (1) | T iX7NH, H iX7NH | - |
| enable taken while the circuit is open | 1 (1) | T iX7NH, H iX7NH | - |
| enable taken in a fault | 2 (1) | T both, H both | 1 |
| a given-up axis takes moves | **none** | T both, H both | - |
| nothing is ever given up | 3 (2) | T both, H both | 1 |
| a cut-off homing keeps a kept reference | **none** | H both | - |
| a reference always outlasts power off | 5 (4) | H both | 1 |
| a kept reference is lost | 7 (5) | T both, H both | 2 |
| a fault leaves the reference | 1 (1) | H both | - |
| what ran goes on after an enable | 8 (2) | T iX7NH, H both | 6 |
| a lost stage comes back by itself | 6 (5) | T iX7NH, H both | 1 |
| a lost stage is not raised | 2 (2) | T iX7NH, H both | - |
| a stopped homing gives a reference | 3 (2) | T both, H both | 1 |
| a stop does not drop a hold under way | 1 (1) | T iX7NH | - |
| a hold of a held move is refused | **none** | T iX7NH, H iX7NH | - |
| a resume makes no move | 5 (1) | T iX7NH, H iX7NH | 4 |
| a speed replaces a move | **none** | T both, H both | - |
| a home does not clear a failed one | 2 (2) | T both, H both | - |
| a failed homing leaves the old reference (ECOMODUL) | **none** | H ECOMODUL | - |
| a failed homing is not raised | 3 (2) | H both | 1 |
| the drive's own quick stop is not seen | 1 (1) | H ECOMODUL | - |
| a fault reset switches the stage on | 6 (2) | T both, H both | 4 |
| a reset without a fault is taken | 2 (2) | T both, H both | - |
| an enable that is not taken is not raised | 2 (2) | E both | - |
| a standing iX7NH is not halted | 35 (9) | T iX7NH, H iX7NH | 26 |
| no shutdown under an open circuit | 7 (1) | T iX7NH, H iX7NH | 6 |
| the reference is not told while off | 2 (1) | T both, H both | 1 |
| a hold is not told | 5 (1) | T iX7NH, H iX7NH | 4 |
| a stop is refused before a switch-off | 1 (1) | T both | - |
| an enable is taken before a switch-off | 1 (1) | T both | - |
| a refused disable in motion is taken | 3 (1) | H both | 2 |
| a disable switches off in motion | 3 (2) | T both, H ECOMODUL | 1 |
| at once stops first | 4 (1) | **not found** | 3 |
| a hold forgets the end of the move | 4 (0) | T iX7NH, H iX7NH | 4 |
| an abandoned end is kept | 1 (1) | H both | - |
| a stop keeps the end of the move | 3 (1) | T both, H both | 2 |

## Wrong in the draft itself (not changed)

1. **`crates/ethercat-realtime/src/cycle/target.rs:275`** (`took`, last arm): an `Enable` to an axis that is already on clears where its move ends, while the move goes on. `move_profile` (`functions/utility.rs:368`) then takes the move for another one and drops the speed changes left. Seen in a temporary test: an axis that had to speed up at a position stayed at the old speed; one that has to slow down would not. **Urgency: high** for a machine that uses speed changes.
2. **`crates/ethercat-realtime/src/cycle/target.rs:250`** (`drop_abandoned_end`): when an ECOMODUL brakes by itself, the end of the cut-off move stays. A move by a distance then starts from that end and not from where the axis stands. Medium. The histories showed the end that stays; a move by a distance after it was not tried.
3. **`crates/ethercat-devices-axis/src/axis.rs:552`**: a homing the drive never started is not given up once Homing Attained was seen low. The axis reads Homing for ever, without `command_not_taken`; a stop still works. Medium.
4. **`crates/ethercat-devices-axis/src/axis.rs:478`**: a fault reset also clears `power_lost`, though the axis was not enabled again. Low.

The model leaves out 1 and 2 with `tells_move_end` and 3 with the limit on `NotTaken(Home)`. Once they are fixed, both can go and the model gets smaller.

## Replaced tests

The first 50 in `ix7nh.rs`, then 15 in `ecomodul.rs`, the last in `axis.rs`:

`a_hold_on_an_axis_that_is_not_homed_is_refused_for_having_no_move`, `a_move_before_homing_is_refused`, `a_hold_without_a_move_is_refused`, `a_resume_without_a_held_move_is_refused`, `a_reset_without_a_fault_is_refused`, `a_speed_or_a_torque_before_homing_is_refused`, `homing_ends_idle_at_the_reference`, `a_failed_homing_is_raised_leaves_the_axis_unhomed_and_clears_when_homing_starts_again`, `a_move_ends_idle_at_its_target`, `a_stopped_move_doesnt_resume`, `a_move_cut_off_by_a_lost_power_stage_a_fault_or_a_disable_does_not_go_on_after_an_enable`, `a_kept_reference_takes_the_next_move_after_a_move_was_cut_off`, `a_stopped_move_does_not_go_on_after_a_homing`, `a_move_after_a_stop_goes_to_the_new_target`, `a_held_move_stands_until_resumed_and_then_reaches_its_target`, `an_opened_safety_circuit_stops_a_move_for_good_and_refuses_motion`, `a_power_stage_lost_unasked_stays_off_until_an_enable`, `a_power_stage_lost_unasked_is_raised_until_the_axis_is_enabled_again`, `an_enable_after_a_stop_and_a_lost_power_stage_switches_the_power_stage_on`, `an_enable_after_a_stop_and_a_disable_switches_the_power_stage_on`, `an_enable_after_a_fault_and_its_reset_switches_the_power_stage_on`, `the_power_stage_is_off_from_the_start_until_an_enable`, `a_home_while_the_power_stage_is_still_coming_on_is_refused`, `an_axis_whose_power_stage_is_still_coming_on_answers_not_enabled_before_not_homed`, `behind_a_kept_reference_nothing_is_queued_before_the_power_stage_is_back_on`, `a_power_stage_a_fault_takes_is_a_drive_fault_and_no_lost_power`, `a_disable_switches_the_power_stage_off_until_an_enable_and_the_axis_is_homed_again`, `a_disable_during_a_move_ends_the_move_for_good`, `a_disable_in_motion_stops_the_axis_and_switches_it_off_once_it_stands_where_nothing_is_stated`, `where_a_disable_in_motion_is_refused_it_is_rejected_as_busy_and_the_move_goes_on`, `where_a_disable_in_motion_switches_off_at_once_the_power_stage_goes_off_without_a_stop`, `an_axis_being_stopped_for_a_disable_takes_a_stop_and_a_disable_and_rejects_every_other_command`, `a_disable_of_a_standing_axis_switches_it_off_whatever_is_stated_for_one_in_motion`, `a_disabled_axis_refuses_every_command_that_would_move_it_and_takes_a_stop`, `an_enable_without_a_disable_before_it_changes_nothing`, `an_enable_is_refused_while_the_drive_is_faulted_and_a_reset_leaves_a_disabled_axis_off`, `a_homing_run_cut_off_by_a_disable_leaves_no_reference_also_where_it_is_stated_as_kept`, `a_reference_the_machine_states_as_kept_outlasts_a_disable`, `a_reference_the_machine_states_as_kept_outlasts_a_power_stage_lost_unasked`, `a_fault_takes_a_reference_also_where_it_is_stated_as_kept`, `an_axis_tells_whether_it_has_its_reference_also_while_it_is_switched_off`, `an_enable_is_refused_naming_the_safety_circuit_while_it_is_open`, `a_fault_forgets_where_the_last_move_ended`, `a_stop_ends_a_followed_speed_and_the_axis_stays_where_it_stopped`, `a_move_is_refused_while_a_speed_is_followed_and_reaches_its_target_after_a_stop`, `a_move_that_was_stopped_does_not_resume_once_a_speed_followed_after_it_is_stopped`, `a_fault_ends_a_followed_speed_for_good`, `a_fault_is_still_reset_while_the_safety_circuit_is_open`, `a_command_the_drive_does_not_take_in_time_is_given_up_until_the_axis_is_homed`, `an_enable_the_drive_does_not_take_in_time_is_given_up_until_the_next_one`, `a_home_before_enable_is_refused`, `a_move_before_enable_is_refused`, `a_move_before_homing_is_refused`, `a_stopped_homing_run_leaves_the_axis_unhomed`, `an_axis_the_module_brakes_by_itself_moves_until_it_stands_and_does_not_go_on`, `a_homing_the_module_brakes_by_itself_leaves_the_axis_unhomed`, `disable_drops_the_power_stage_and_the_axis_is_homed_again`, `a_reference_the_machine_states_as_kept_outlasts_a_disable`, `a_power_stage_lost_unasked_is_raised_until_the_axis_is_enabled_again`, `a_homing_error_is_raised_leaves_the_axis_unhomed_and_clears_when_homing_starts_again`, `a_reset_without_a_fault_is_refused`, `a_stop_forgets_where_the_move_it_ended_was_going`, `switching_the_power_stage_off_forgets_where_the_last_move_ended`, `a_command_the_drive_does_not_take_in_time_is_given_up_until_the_axis_is_homed`, `an_enable_the_drive_does_not_take_in_time_is_given_up_until_the_next_one`, `a_stop_while_a_hold_brakes_drops_the_held_move`
