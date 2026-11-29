# Later difficulties: the register

Step 1 of the plan in `later-stage-difficulties-check.md` (*Decision*, reviewed 2026-11-28). What the learner and
the environment interface assume about the world, each assumption with the catalogue rows
(`later-stage-difficulties-catalogue.md`) that break it, and a prediction per row written before its probe runs.
Read from the code at `043b1b6` (branch `work/later-difficulties`, the same code as main's `07e7608`).

A prediction is scored when the row's probe runs: *right*, *wrong*, or *not decided* (the probe could not separate
the cases). The tally at the end says how far the register can stand in for runs.

## 1. The interface's contract

The learner's side of `Environment` (`packages/gcrl/src/gcrl/environment.py:7-22`) and which difficulties cannot
supply a field as it is defined.

| Field | What it assumes | Cannot be supplied as defined by |
|---|---|---|
| `observation_low`, `observation_high` | The observation is bounded, the bounds known in advance; the learner scales by them | K17 momentum (velocity has no natural bound), K19 a changing world (drifting ranges), K23 no hints. A picture (K9) has bounds, but per pixel they say nothing about places |
| `action_dimensions` | Actions are points of the unit ball of this many dimensions | K16 a game's own buttons (a finite set, not a ball), K24 dead or saturating action dimensions (a ball, but not all of it acts) |
| `step_scale` | One number says how far a step can move the observation at most | K8 the cars (position and heading move by different amounts), K9 pictures, K17 momentum (a step's reach depends on the velocity), K20 an arm, K23 |
| `moves_observation` | A yes or no on whether an action moves the observation directly | Every row where the answer is partly yes: K7 headwind (yes, against a current), K17 momentum (no: it moves the velocity), K18 delay (yes, late), K20 an arm (the end moves, the joints do not map linearly) |
| `reset`, `step` | One stream; a reset is the environment's, flagged | K12 losing fits (a reset flagged by `was_reset`); K22 real time does not: the world does not wait for `step` |
| `draw_goal` | The environment can draw a goal for training | Only for the goals-given variant (`collection.py:358`); no row needs it |

Scoring side (never shown to the learner): `cost` and `best_cost` exact by construction for the rows marked E in the
catalogue; `reach` a single number, which fails where one step's reach depends on the state (K17); `cell` and `cells`
need F per world (stage 2's games: a list of rooms, items and mechanics, as `PLAN.md` defines). The truth swaps
`true_steps`, `true_step` are None on every wrapper (`environment.py:188`, `:249`, `:272`).

## 2. The learner's assumptions

| # | Assumption | Where | Broken by |
|---|---|---|---|
| A1 | `step_scale` measures a step: tries, landmark radius, predicted travel and time targets are in its unit | `collection.py:263`, `:312`; `graph.py:287`; `time_to_goal.py:205` | K8, K9, K17, K20, K23 |
| A2 | `moves_observation` switches the learner's behaviour: aiming straight at the goal, sparing tries near the goal, and which time targets count | `collection.py:264`, `:303`; `time_to_goal.py:86`, `:177` | K7, K8, K17, K18, K20, K23 |
| A3 | Observation bounds are known and scale every network's input | `time_to_goal.py:101`, `step_model.py:43`, `value_function.py`, `graph.py` | K17, K19, K23 |
| A4 | A state within one learned step of the goal reaches it in one step: time targets under 2 do not count where actions move the observation, and LRTA* raises nothing within one learned step | `time_to_goal.py:23`, `:84-86`; `graph.py:182` | K8 (findings 67 to 71), K17 (overshoot), K18 |
| A5 | Euclidean distance between observations, over `step_scale`, says how near two places are | `graph.py:287`; `collection.py:312` | K8 (heading as cosine and sine), K9, K10 (two places that look alike), K20 |
| A6 | The first two observation coordinates are the position, and directions of action are 2-D sectors | `collection.py:108-132` | K9, K16, K20, K21 (the object's coordinates are not the agent's), K23 if the order is shuffled |
| A7 | Both action heads are made for actions of 2 dimensions: the "discrete" head is a grid over the 2-D square, and `head` refuses any other number (added 2026-11-28 after K24) | `actions.py:1-5`, `:49`; `config.py:80` | K16, K24, K20's arm |
| A8 | The observation is the state: nothing hidden matters (no memory of the past) | the whole learner | K10, K11 (a switch not shown), K17 without velocity in the observation, K18 |
| A9 | The world does not change during a run: everything stored stays true | the store keeps every step | K13, K19 |
| A10 | Every place stays reachable: nothing has to be avoided | no notion of risk anywhere | K12 |
| A11 | The learned time, where one is used (`time_to_goal` "quasimetric"), is an interval quasimetric embedding (IQE), which goes to 0 as a state nears the goal from any side | `time_to_goal.py:3`, `config.py:101`; finding 70 | K8 (finding 70: it cannot hold the Dubins car's time), K17 (a state at the goal moving away fast is not at 0) |

## 3. Predictions

Written 2026-11-28, before any probe of these rows runs. R11c's pass rule: within a fixed share of the plain world's
score; where the learner fails the plain world, above a crippled learner; otherwise reported only.

| Row | Prediction | Rests on |
|---|---|---|
| K23 hints withheld (`step_scale`, `moves_observation`, bounds estimated from the learner's own data) | Fails: seeing slows and reaching drops on the maze, since tries, the landmark radius and time targets lose their unit. **Scored 2026-11-28: right** (finding 73) | A1, A2, A3 |
| K17 momentum on the maze | Fails: overshoot and circling near goals; the learned time rates fast passes as arrivals. **Scored 2026-11-28: right** on the verdict (finding 74); overshoot and circling not looked at | A2, A4, A11 |
| K18 delay of one or two steps | Fails at two steps, may pass at one: the step model learns a delayed map only if the queued action is in the observation. **Scored 2026-11-28: right** at two steps (finding 74); one step not run | A8, A4 |
| K24 dead action dimensions (extra dimensions that do nothing) | Passes if the dimensions are added beyond the first two; fails if they replace one of them. **Scored 2026-11-28: wrong.** The learner cannot run at all: `actions.head` refuses actions of other than 2 dimensions (`actions.py:49`); the register missed that A7's grid and the continuous head share this limit | A6 |
| K20 random embedding of the observation in many dimensions | Fails: distances, sectors and positions are read from the raw coordinates. **Scored 2026-11-28: wrong.** It passes the rule (J^record 0.0066, seeing as fast): the map keeps distances, so A5 holds, and A6's sectors cost nothing visible. Its J of 0.32 comes from A2 instead (finding 75) | A5, A6 |
| K10 partial view | Fails | A8 |
| K11 a switch elsewhere opens a door | Fails when the switch's state is not in the observation; seeing stops at the door | A8 |
| K12 a trap that restarts at the start | Seeing passes (a reset is flagged and the learner already lives with resets); reaching passes | A10 holds only loosely: no risk is needed when a trap costs time only |
| K19 walls or wind that change slowly | Fails late in a run: the store keeps outdated steps | A9 |
| K16 a game's buttons | Cannot run: the interface has no finite action set (section 1) | A7, contract |
| K25 a sensor stuck one step in ten | No prediction was written before it ran (a gap of the register); result: passes (finding 76) | A8 |

## 4. Tally

What it shows after pass 1: the register named the failing rows right where a hint or a hidden state is missing
(A1 to A3, A8), and was wrong twice on what an assumption costs: a limit it did not list (both action heads take 2
dimensions) and a rule it listed under the wrong row (A2's LRTA* rule, not A5, makes the embedding's J high).

| | right | wrong | not decided |
|---|---|---|---|
| Predictions scored | 3 (K23, K17, K18) | 2 (K24, K20) | 0 |
