# Draft (round 1): the difficulty catalogue and the learner's assumption register

A throwaway draft of the leading option's first two layers (O5: the register, and the catalogue the probes are built
from). Not a decision. Written 2026-11-28 from the code at `07e7608` and the plans.

## 1. Assumption register (zero run time; the first early warning)

Each row is something the present learner (`packages/gcrl/src/gcrl/`) assumes about its world, where in the code, and
which difficulty of goals 1 and 2 breaks it. "Probe" names the catalogue row that would show it on the learner.

| # | Assumption | Where | Broken by | Probe |
|---|---|---|---|---|
| A1 | The environment says how far one step moves the observation (`step_scale`) | `collection.py:263`, `graph.py:287`, `time_to_goal.py:205`, `step_model.py`, `learner.py` | Pictures (K9), any robot whose observation is not a position (K20), games (K16) | P-hint: run with `step_scale` estimated from data |
| A2 | The environment says whether an action moves the observation directly (`moves_observation`) and the learner switches behaviour on it (aiming straight at the goal, sparing tries near the goal, which time targets count) | `collection.py:264`, `:303`; `time_to_goal.py:86`, `:177` | Everything not a point mass: cars (K8, now), momentum (K17), arms (K20), games (K16) | P-hint |
| A3 | Observation bounds are known in advance and used for scaling | `time_to_goal.py:101`, `step_model.py:43`, `value_function.py`, `graph.py` | Unbounded or drifting observations (K19), velocities (K17), pictures (K9: bounds known, but meaningless per pixel) | P-hint |
| A4 | A state within one learned step of the goal reaches it in one step: time targets below 2 are not counted where actions move the observation, and LRTA* raises nothing within one learned step | `time_to_goal.py:23`, `:84-86`; `graph.py:182` (finding 67) | Non-holonomy (K8: already fails), momentum (K17: overshoot), delay (K18) | K8 cars (exists), K17 |
| A5 | Euclidean distance between observations, over `step_scale`, measures how far apart two places are (landmark graph radius, nearness) | `graph.py:287`; `collection.py` (`EARLY_REACH * step_scale`) | Pictures (K9), noise coordinates at scale (K3: partly handled), heading as an angle (K8), aliasing (K10) | K9, K10 |
| A6 | Directions of action are 2-D sectors of the first two coordinates, and the first two observation coordinates are the position | `collection.py:108-132` | Any action space not 2-D (K16 games, K20 arms), observation orders not starting with position (K9, K20) | P-hint, K16, K20 |
| A7 | The "discrete" action head is a grid over the 2-D unit square | `actions.py:1-5`, `config.py:80` | A game's own buttons (K16) | K16 |
| A8 | The observation is the state (Markov): nothing hidden matters | the whole learner (no memory) | Partial view (K10), delay (K18), momentum without velocity in the observation (K17), locks whose state is not shown (K11) | K10, K11, K17, K18 |
| A9 | The world does not change during a run: stored experience stays true | the store keeps every step (question 2) | A world that changes (K19), others that move (K13) | K19, K13 |
| A10 | Every place stays reachable (no irreversible step): the learner never needs to avoid anything | no notion of risk anywhere | Losing (K12), doors that close for good (K12) | K12 |

Stress test of the register on what is already known: A4 is finding 67's explanation, and the register would have
named the rule from `time_to_goal.py:84-86` alone. But finding 68 shows that relaxing that rule (`dubins-near-goal`)
left J^record unmoved beyond the spread between seeds, so the register's hit is a hypothesis, not a verified
prediction (corrected after the bias check). A1, A2 and A6 are not covered by any finding yet; no world of stage 1
withholds them, because every world supplies them.

Correction (bias check, verified at `environment.py:137-165`, `:188`, `:249`, `:272`): the wrappers exist for the
maze only, pick one variant at a time, and drop the exact truth. "Fifteen rows are wrappers on worlds that exist"
below means wrappers still to be written, made composable, each with its own cost.

## 2. The catalogue (what the probes are built from)

Stage tags: 1 and 2 from `PLAN.md`; 3 and 4 from `long-term-plan.md`; "G1"/"G2" are difficulties the goals imply
that no written stage holds. Form: W = a wrapper on an existing world, T = a tiny world of its own, X = an external
world. Truth: E = exact as now, A = approximate (planner, reference agent, or the inner world's cost of the
position).

| # | Difficulty | Stage | Exists now | Form | Truth |
|---|---|---|---|---|---|
| K1 | Unknown walls, far parts | 1, 2 "Far" | maze layouts | — | E |
| K2 | No resets, one stream | 1 | every run | — | E |
| K3 | Meaningless noise in the observation | 1, 2 "Noise" | `with_noise` | — | E |
| K4 | Noise one can walk up to (television) | 1 | television variant | — | E |
| K5 | A random part in every step | 1, 3 | `with_random_step` | — | E (expected cost) |
| K6 | Way there and way back differ | 1 | `with_one_way_door` | — | E |
| K7 | Reaching only by pushing on | 1 | headwind world | — | E |
| K8 | Cannot move sideways; goals with heading | 1 | Dubins, Reeds-Shepp | — | E |
| K9 | A picture as the observation | 2 | no | W: render any 2-D world | E (state behind it) |
| K10 | Partial view, aliasing | 2 "Partial view" | no | W: egocentric crop of K9 | E |
| K11 | A part that opens after something done elsewhere | 2 "Locked" | no | W: switch + door on the maze | E (graph over position x switch) |
| K12 | Losing, restart at the same place; a door that closes for good | 2 "No way back" | no | W: trap cells on the maze | E for reachable goals; J needs a rule for the rest |
| K13 | Things that move by themselves | 2 "Others" | no | W: a moving obstacle | A |
| K14 | A part reached only by repeating | 2 "Repeating" | no | W: a door after N presses | E (graph over position x count) |
| K15 | Precise control | 2 "Skill" | no | W: narrow bridge, or speed band | E for the bridge |
| K16 | Discrete controls, a game's own buttons | 2 | no | W: buttons mapped to moves, some dead | E |
| K17 | Momentum: velocity in the state, braking | 3 | no | W: double integrator on the maze; T: on the torus | A (or E by search on a grid of velocity) |
| K18 | Delay between observing and acting | 3 | no | W: action queue | E (cost of the position; the best step is delayed) |
| K19 | A world that changes during a run | 3 | no | W: walls or wind that move slowly | A |
| K20 | More dimensions; redundant bodies (an arm) | 3 | no | W: random embedding of the observation in many dims; T: planar arm | E for the embedding, A for the arm |
| K21 | Objects to push; goals about objects | 3 | no | T: a box on the plane | A |
| K22 | Real time at a control rate, for days; bounded memory | 4 | no | the harness, not a world: acting must fit a tick | — |
| K23 | Unscaled, unbounded observations; the environment gives no hints | G1, G2 | no | W: withhold `step_scale`, `moves_observation`, bounds (A1-A3) | E |
| K24 | Actions that saturate, dead zones, extra useless action dimensions | G1 | no | W | E |
| K25 | Sensor faults: stuck or dropped observations | G1 | no | W | E |
| K26 | Sparse, rare events that matter (a door open only at times) | G2 | no | W: timed door | E (graph over position x time) |
| K27 | Very long horizons (hundreds of steps between parts) | G2 | no | W: a long layout or a chain of locks | E |

Twenty-seven rows; the list is meant to grow (a row is added when a run, a finding or a plan names a difficulty no
row holds). Eight exist now; fifteen are wrappers on the maze or the cars; three need a tiny world of their own
(K17's torus form, K20's arm, K21's box); K22 is a property of the harness.

## 3. How the uses read off it (sketch)

- Early warning: the register (now), then each probe at one fixed strength, after each confirmed agent, two seeds.
- Gate (R7): rows tagged with the stage and earlier must pass at a level set by the owner; the rest reported.
- Together: a screening design over the probes' switches (pairs), and at the last check every switch on.
- No tuning (R5): what the gate reads is run on sealed instances (fresh layouts, seeds, strengths) never used while
  developing; the early warning uses visible ones.
