# Later stages' difficulties, checked on the learner: rounds

## Replaced requirements
| # | Requirement | Reason | Source | Replaced by (round) |
|---|---|---|---|---|
| R1 | The difficulties the later gates require can be checked on the learner | The stated need | user, 2026-11-28 | R1b (problem formulation): scope widened to everything goals 1 and 2 could bring |
| R1b | Every difficulty goals 1 and 2 could bring can be checked on the learner, alone and together, from stage 1 on, beyond the written stages | Stage 1's worlds may let the learner pass with methods that do not survive later stages | user, 2026-11-28 | R1c (round 1): a growing catalogue, plausible pairs, all on at the last check |
| R5 | The learner's settings are never chosen from the check's results | A check tuned on shows nothing about generalisation | `PLAN.md`; user, 2026-11-28 | R5b (round 1): only numeric settings; design changes after a warning allowed |
| R11 | A row's pass level at a gate comes from one rule, the same for every row (e.g. within a factor of the plain world or a reference line) | The owner chose a rule | user, 2026-11-28 | R11b (round 2): the base is a knockout |
| R3 | The learner's score there is exact: cost, best step, reach and F known from the true state | `PROBLEM_STATEMENT.md` scores with the environment's cost | `PROBLEM_STATEMENT.md`; `PLAN.md` *Measures* | R3b (problem formulation): the owner accepts approximate truth |

## Round 1
Problem formulation in two question calls (purpose: early warning, last check, gate; worry that stage 1 misleads;
scope everything for goals 1 and 2; gate passes its own and earlier stages; diagnosis should; approximate truth fine;
first warning before stage 1's gate; values little run time and no tuning). Problem confirmed 2026-11-28.

Discovery: five generators (A RL benchmarks, B software testing, C assessment science, D the project's code, E theory
and nature), eight options each, reports in `later-stage-difficulties-check.discovery/`. Claude added O2 (do
nothing), O3 (simplest: hints withheld), and three composites O4, O5, O6 that assemble the generators' parts.
Merged: none; O3's process variant (an assumption review per idea) folded into D3 as its variant, since it shares
D3's cells.

Draft: `later-stage-difficulties-check.drafts/r1-catalogue-and-register.md`: the register of ten assumptions from the
code, and a catalogue of 27 difficulties with stage tags, form and truth. Stress test on what is known: the register
written from `time_to_goal.py:84-86` names finding 67 without a run. Not run on the learner (a spike needs the
owner's go-ahead).

Searches: generators' searches are in their reports (bsuite, Procgen, Minigrid, Craftax, XLand-MiniGrid, OGBench,
Kinetix, RWRL suite, Distracting Control, MDP Playground, PAIRED/ACCEL/POET, OMNI-EPIC, Genie; NIST ACTS, SOTIF/ISO
21448, OpenSCENARIO, delta debugging, mutation testing, Ladder/Thresholdout; IRT, cognitive diagnostic models,
Animal-AI, EBT, MOST, continual reassessment; Lie algebra rank condition, HALT, reverse stress testing). Claude's own:
WebSearch for realworldrl_suite (confirmed switchable challenges), bsuite (confirmed diagnostic purpose), Kinetix
(confirmed existence; licence only from an aggregator). Code read: `environment.py`, `collection.py`,
`time_to_goal.py`, `graph.py`, `actions.py` at `07e7608`.

Checks of round 1. Rejection check: R5 was read as demanding sealed instances, a means; rescored A2, B1, C5, D1, E2
(now tie with O4), C8 (not applicable to trailing, waits on open question 2), O6 (R7, R5, R6, R2 to ✓; its summary
already freezes finds), A6/D7 R4 (adapter build is R9, not run time), and cells without reasons (O3, A4, B2) and
inconsistencies (A1/D4, B7/E6/D2, A7/C2/E8). O4's lead now rests on R-cited cells equal to D1's, plus gains no
requirement covers (tie-breakers). Bias check: verified that wrappers are maze-only, one at a time, and drop truth;
finding 68 makes the register's finding-67 example a hypothesis; added O7 (stage 2's games now), O8 (interface
contract audit), O9 (widen stage 1's gate), O10 (theory review), O11 (the owner's world with switches); unfolded D7
from A6 and E7 from B5; R1b, R5, R6 rewordings as the bias check proposes them are open questions 2, 6, 7, for the
owner (not adopted).

Answers of round 1: stand-ins are enough (R10); covered = a growing list with plausible pairs, all on at the last
check (R1c replaces R1b); "no tuning" forbids only picking numeric settings to pass a probe (R5b replaces R5). Effects:
no sealed set is needed (B6, C3 lose their place in O4; step 7 dropped); real-kind worlds (A4, A6, B8) lose their
reason; search (O6) and higher-order coverage (O5) lose theirs. O4 stays leading.

## Round 2
Answers of round 1's follow-up: pass levels by one rule (R11); no spike before the decision is reviewed; the gate
use's need confirmed (R6b). Rescored: R1c makes O4 the only option holding a growing catalogue, pairs and rows beyond
the maze, breaking the round-1 tie; the seal left O4 (R5b).

Checks of round 2. Rejection check: stale records still argued the round-1 tie; B6/C3 still cited step 7; O4 still
counted the seal; C8 rested on a stale question (rescored on R5b, now trailing on R2, R7, R8); O11's R8 ~ was a cost
O4 carries too (now ✓); unexplained ~ cells given reasons; O4's costs overstated: wrappers keep `cost` and
`best_cost`, dropping only the truth swaps (verified `environment.py:240-249`). Bias check: "handles" undefined
(learning there or carrying over); knockouts are a need, not a tie-breaker; R11's plain-world example fails on the
cars; rows without a stage have no gate rule; R1c's pairs against R4; R1c, R10, R11 wording carries mechanisms
(maze, factor of the plain world) as examples; `with_noise` and `with_random_step` nest on any environment (the
limit is `variant_from_params` and `world()`); O7 is costly; the last check lacks pictures and buttons until the
interface is widened. Added O12 risk ranking, O13 rotation, O14 proxies, O15 transfer only. Questions 1 to 5 open.
No web search this round.

Answers of round 2: "handles" = learning from scratch ("The carry-over can probably handle fewer situations, so it
would have to be learned from scratch"), R12, must; knockouts should (R13); pass base = a knockout (R11b replaces
R11). O15 not applicable (R12). Every probe is a run from scratch, so R4 weighs on how runs are shared (question 2).

## Round 3
Answers of round 2's follow-up: rows without a knockout are report-only (R14); runs ranked by risk (R4b, O12 joins
O4); unstaged rows gated at the last gate (R15). No new options; no ranking change. Matrix gains R11b and R12 columns.

Checks of round 3. Rejection check: stale R6/R5/R11 citations fixed; leader's cells corrected to ~ R4; R13, R14, R15,
R4b given columns; O5 rescored (R4 ~ within a budget, R8 ✓, R1c ✓), so it trails O4 on R2 only; O14's R12 rejection
was a stretch (rescored); O11's interface cost is O4's too. Bias check: R11b with R14 never gates rows whose
difficulty no part of the learner addresses (verified: `config.py:60-129` has no part for noise, delay, partial view,
a changing world or buttons), proposed O16 (plain-world drop); R11b passes a learner that only beats its knockout;
R12 makes every gate row a gate-sized run, uncosted; R5b's reason applies weakly to design changes too (kept: the
owner chose); R4b and R1c wording carry mechanisms; R9 moved to Situation; added O17 (upper anchor), O18 (existing
worlds as first rows), O19 (register predictions). Claude decided probe sizes and "plausible pairs" under the
how-to-measure rule.
