# Later difficulties: the catalogue

Step 2 of the plan in `later-stage-difficulties-check.md` (*Decision*, reviewed 2026-11-28). One row per difficulty
of goals 1 and 2. A row is added whenever a finding or a plan names a difficulty no row holds (with the date and the
source). The register (`later-stage-difficulties-register.md`) says which assumptions each row tests and predicts its
result.

Columns:
- **Stage:** 1, 2 from `PLAN.md`; 3, 4 from the notes' `long-term-plan.md`; "none" for difficulties the goals imply
  and no written stage holds (gated at the last gate).
- **Probe:** what exists, or the form to build: W a wrapper on a world that exists, T a small world of its own, G one
  of stage 2's games.
- **Truth:** E exact, A approximate.
- **Plain world:** the same world without the difficulty, which the pass rule compares with.
- **Crippled learner:** a learner lacking the part the row tests, for rows whose plain world the learner fails.
- **Risk:** the order runs are spent in (1 first): how likely the row breaks the learner, how costly finding out
  late would be, how much the probe costs. Claude's judgement, 2026-11-28, from the register.
- **Result:** the latest, with its finding; the pass rule is not applied yet (no gate has read a row).

## The cost of a probe (step 3, measured 2026-11-28 from existing run records, no new run)

One probe is a run from scratch in stage 1's condition (one environment, no resets, a gradient step every 5 steps,
12,000 steps, 7.2 to 9.1 x 10^8 operations per step):

| Run | Members | Steps | Seconds | Alone on the GPU |
|---|---|---|---|---|
| `20261128-142805-worlds-dubins` | 4 seeds | 12,000 | 296 | yes |
| `20261128-141733-worlds-headwind` | 4 seeds | 12,000 | 630 | no: started with `-141811-worlds-reeds-shepp` (612 s) |
| `20261128-150801-dubins-long` | 2 seeds | 48,000 | 807 | yes |

So about 6 ms per member-step with four members batched, compiling included. An early-warning probe (one layout,
two seeds, 12,000 steps) costs about 3 to 5 minutes; all nineteen rows to build, once, about 1 to 1.5 hours. A gate
probe (nine layouts, three seeds: 27 members) is not measured; scaled linearly from four members it is about half
an hour per row, which is a guess until a 27-member run is timed. Rows whose difficulty needs longer runs (finding
66: the cars do not move in 12,000 steps) cost in proportion to their steps.

## Rows that exist now

| # | Difficulty | Stage | Probe | Truth | Plain world | Crippled learner | Risk | Result |
|---|---|---|---|---|---|---|---|---|
| K1 | Unknown walls, far parts | 1, 2 "Far" | the maze, layouts 01 to 20 | E | — (the maze is the plain world) | — | — | stage 1's own gate |
| K2 | No resets, one stream | 1 | every run in stage 1's condition | E | the same run with resets | — | — | stage 1's own gate |
| K3 | Meaningless noise in the observation | 1, 2 "Noise" | `--variant noise` | E | the maze | — | 3 | seeing not fooled: 95 % of F in 7,267 to 17,703 steps, against 17,289 to 33,103 when the curious action is random; plain maze 14,461 and 19,299 (finding 34's agent, layout-01, 2 seeds) |
| K4 | Noise one can walk up to | 1 | `--variant television` | E | the maze | — | 3 | as K3 (finding 34) |
| K5 | A random part in every step | 1, 3 | `--variant random-step` | E (expected cost) | the maze | — | 5 | seeing: 95 % of F at 13,670 and 24,192 steps, plain maze 14,461 and 19,299 (finding 34's agent, layout-01, 2 seeds); reaching not measured |
| K6 | The way there and the way back differ | 1 | `--variant one-way-door` | E | the maze | — | 6 | seeing: 95 % of F at 14,716 and 18,476 steps, plain maze 14,461 and 19,299 (finding 34's agent, layout-01, 2 seeds); reaching not measured |
| K7 | Reaching only by pushing on | 1 | `headwind` | E | none built (HEADWIND = 0 would be it, `headwind.py:37`) | — | 4 | does not get into the corridor: C 0.87, the room alone 0.86, never deeper than 0.12 to 0.33 of it (finding 65) |
| K8 | Cannot move sideways; goals with heading | 1 | `dubins`, `reeds-shepp` | E | none (a point on the same torus is not built) | none yet: the learner fails its own world, and no part of it is for heading | 1 | fails: Dubins J 0.48 to 0.49 throughout, J^record 0.48 to 0.41; Reeds-Shepp J 0.49 to 0.33 (findings 66 to 68); the learned time cannot hold the car's time (69, 70); a goal with an extent helps search but not the IQE (71). Reported only (R14b) |

## Pass 1 (2026-11-28): the rows built so far

The present agent (`budget-every-5`'s settings), `layout-01`, seeds 0 and 1, one environment, 12,000 steps; the rule
of C12 (factor 1.5 against the plain maze: 95 % of F at 1,478 / 1,239 steps, J^record 0.0093 over the last five
evaluations). Runs `20261128-194342-later-plain` to `-200123-later-sensor-faults`; findings 73 to 77.

| # | Variant | Result | Rule |
|---|---|---|---|
| K23 | `no-hints` | level at 1,418 / 2,418; 95 % of F at 2,706 / 1,851; J^record 0.017; J 0.35 | fails |
| K17 | `momentum` | never at the level; 95 % of F at 1,945 / 1,331; J^record 0.130 | fails |
| K18 | `delay` | never at the level; 95 % of F at 2,041 / 2,034; J^record 0.103 | fails |
| K20 | `embedded` (the 16-coordinate embedding; the arm is not built) | level at 1,241 / 1,086; 95 % of F at 1,441 / 1,223; J^record 0.0066; J 0.32 | passes; J reported (finding 75) |
| K25 | `sensor-faults` | level at 831 / 831; 95 % of F at 1,601 / 1,425; J^record 0.012 | passes |
| K24 | `dead-actions` | cannot run: `actions.head` takes 2 dimensions only | fails |

No pairs: every plausible pair holds a row that fails alone. Not built, and why:
- K19 (a world that changes): the evaluation runs in fresh environments that do not know the training's time, so a
  world that changes with time cannot be scored as it stands at an evaluation; the harness needs the world's time
  passed to the evaluation first.
- K10 to K16: stage 2's games (`APPROACH.md`, *Stage 2: the order*), built with stage 2. Re-ranked the same day:
  K10 to K15 are built first as wrappers on the maze; K9 and K16 stay with stage 2.
- K21 (a box), K26 (a timed door), K27 (a long horizon), K20's arm: next passes, in risk order.

## Rows to build, in risk order

| # | Difficulty | Stage | Probe | Truth | Plain world | Crippled learner | Risk |
|---|---|---|---|---|---|---|---|
| K23 | The environment gives no hints (`step_scale`, `moves_observation`, bounds) | none | W: on the maze, the learner estimates them from its own data | E | the maze with hints | — | 2 |
| K12 | Losing, back at the start; a door that closes for good | 2 "No way back" | G / W: trap cells | E for reachable goals | the maze | — | 7 |
| K11 | A part that opens after something done elsewhere | 2 "Locked" | G / W: a switch and a door on the maze | E (over position x switch) | the maze with the door open | — | 8 |
| K14 | A part reached only by repeating | 2 "Repeating" | G / W: a door after N presses | E (over position x count) | the maze with the door open | — | 9 |
| K10 | Partial view, places that look alike | 2 "Partial view" | G / W: an egocentric crop | E | the full view | — | 10 |
| K13 | Things that move by themselves | 2 "Others" | G / W: a moving obstacle | A | the maze | — | 11 |
| K15 | Precise control | 2 "Skill" | G / W: a narrow bridge, or a band of speed | E for the bridge | the maze | — | 12 |
| K24 | Actions that saturate, dead zones, useless action dimensions | none | W | E | the maze | — | 13 |
| K17 | Momentum: velocity in the state, braking | 3 | W: a double integrator on the maze; T: on the torus | A, or E by search over a grid of velocity | the maze | — | 14 |
| K18 | Delay between observing and acting | 3 | W: an action queue on the maze | E | the maze | — | 15 |
| K20 | More dimensions; redundant bodies | 3 | W: the observation embedded in many dimensions; T: a planar arm | E for the embedding, A for the arm | the maze | — | 16 |
| K19 | A world that changes during a run | 3 | W: walls or wind that move slowly | A | the maze | — | 17 |
| K25 | Sensor faults: stuck or dropped observations | none | W | E | the maze | — | 18 |
| K26 | Rare events that matter (a door open only at times) | none | W: a timed door | E (over position x time) | the maze with the door open | — | 19 |
| K27 | Very long horizons | none | W: a long layout or a chain of locks | E | a short layout | — | 20 |
| K21 | Objects to push; goals about objects | 3 | T: a box on the plane | A | the plane without the box | — | 21 |
| K9 | A picture as the observation | 2 | W: any 2-D world drawn | E | the same world by position | — | stage 2's own order |
| K16 | A game's own buttons | 2 | G | E | the same world with continuous actions | — | stage 2's own order (needs the interface widened, register section 1) |
| K22 | Real time at a control rate, for days; bounded memory | 4 | the harness, not a world | — | — | — | stage 4 |

Why this order (re-ranked 2026-11-28, `APPROACH.md` *Later difficulties* item 6 and `long-term-plan.md`
*Changes to `APPROACH.md`*): rows go first by the nearest gate that reads them, then by risk. K8 heads the rows
because it fails now and stage 1's gate reports it; K23 next, because every later stage removes the hints and three
of the learner's assumptions rest on them (A1 to A3), and its fix is in sight (finding 75). Stage 1's own rows K3
to K7 then run again with the present agent (pass 1 had only finding 34's agent, on seeing). Stage 2's rows K10 to
K15 follow as wrappers on the maze (the W form), cheap and before the screen is a second change, K12 first since it
also tests losing kept as an edge back to the start. Stage 3's and no stage's rows last; K17, K18, K20, K25 and K24
have their pass-1 results.

## Rows added

| Date | Row | Source |
|---|---|---|
| 2026-11-28 | K1 to K27 | the research's draft (`later-stage-difficulties-check.drafts/r1-catalogue-and-register.md`) |
