# 0b: information gain from an ensemble against counts, on the oracle code (2026-12-03)

Script `experiments/gcrl-maze/decoder/coverage_infogain.py` (branch `work/infogain`, commit 18b5d79). Oracle code
z = the world's true observation scaled to [−1, 1]. All agents act in 16-D through `curved-actions`; parts, horizon
and area are `coverage_baselines`' (places = cells, mechanics = (cell, world bin)). Belief: 5 MLP heads (2 × 64
swish), each a Gaussian over the next z (mean z + MLP change, one learned σ per coordinate, softly in [0.01, 1]),
different initialisations, own minibatches (2 Adam steps of 64 per environment step, rate 1e-3). Score: 0.5 Σ_dims
log(1 + Var_heads[μ] / mean_heads σ²). Greedy: best of 16 random unit actions per step. Goals: stretches of 50
steps, goal = visited cell of most r(cell) − λ · recorded steps, λ = mean r over visited cells / 50; travel by
replaying the latest recorded action per cell → cell edge, path dropped when the world departs from it or after 5
steps in one cell; greedy after. E3B: φ = z, C = 0.1 I + Σ z zᵀ, bonus at the ensemble-mean prediction, greedy.

## Areas (full horizon: tree-10 21,492 steps, box3 30,000 steps)

Infogain agents 2 seeds (0, 1); baselines 4 seeds (`baselines-16d.log`). ± is the spread over seeds.

| Agent | tree-10 area | tree-10 coverage at 0.1/0.25/0.5/1 | box3 area | box3 coverage at 0.1/0.25/0.5/1 |
|---|---|---|---|---|
| random | 0.193 ± 0.072 | 0.084, 0.135, 0.222, 0.280 | 0.218 ± 0.005 | 0.075, 0.154, 0.239, 0.341 |
| counts (26 sampled actions) | 0.040 ± 0.021 | 0.037, 0.040, 0.042, 0.042 | 0.049 ± 0.001 | 0.028, 0.041, 0.053, 0.066 |
| planner (oracle cells, 26 actions) | 0.415 ± 0.009 | 0.100, 0.230, 0.413, 0.797 | 0.128 ± 0.074 | 0.039, 0.081, 0.135, 0.211 |
| infogain-greedy | 0.157 ± 0.072 (0.085, 0.228) | 0.088, 0.135, 0.177, 0.192 | 0.216 ± 0.010 | 0.062, 0.141, 0.231, 0.360 |
| infogain-goals | 0.214 ± 0.002 | 0.092, 0.179, 0.232, 0.320 | 0.211 ± 0.013 | 0.063, 0.133, 0.226, 0.328 |
| e3b (φ = z) | 0.012 ± 0.002 | 0.011, 0.012, 0.012, 0.014 | 0.013 ± 0.001 | 0.009, 0.011, 0.015, 0.015 |

Goals agent's travel: tree-10 858 goals, 198 arrived, 571 paths dropped; box3 1,198 goals, 17 arrived, 1,071
dropped (replaying a recorded action from elsewhere in a 3-D cell rarely lands in the recorded next cell).

First version, σ depending on (z, a) (`infogain-heteroscedastic.log`): tree-10 greedy 0.151 ± 0.054, goals 0.188 ±
0.022. Its gain was largest where transitions had been seen: trained on deterministic moves, the heads' σ shrinks to
the floor on the data and stays large off it, so the ratio Var[μ]/σ² is small where nothing was seen (test: 0.097 on
the trained region against 0.006 off it). Fixed by one σ per coordinate, the same everywhere; the test now passes.

## Predictions

- tree-10, info gain below the planner and above counts: holds (0.157 / 0.214 against planner 0.415, counts 0.040),
  but greedy is below random (0.193) and goals only 0.02 above it.
- box3, info gain beats counts and the planner: holds (0.216 / 0.211 against counts 0.049, planner 0.128), but it
  only ties random (0.218); no sign that generalisation across actions buys coverage beyond random.
- E3B with φ = z is not a working reference: the bonus zᵀC⁻¹z grows toward the box's corners, the agent goes to one
  and stays (coverage flat from 10 % of the horizon on).

## Cost

Operations per step and seed (multiply-adds, rough): 27,500 parameters over 5 heads; learning 3 × 2 × 64 × 27,500 ≈
11 M; scoring 16 actions ≈ 0.44 M; goals' cell scores amortised over 50 steps ≈ 7 M (tree-10, 796 cells) to 13 M
(box3, 1,458 cells). Wall-clock per step, 2 seeds side by side in one scan, CPU, machine at load about 10 on 12
cores: tree-10 greedy 3.3 ms, goals 4.5 ms, e3b 3.2 ms; box3 greedy 2.2 ms, goals 4.9 ms, e3b 2.5 ms. Worst
stretch (mean per step over 50 steps): greedy 5.6-6.8 ms, e3b 5.3-8.3 ms, goals 58-68 ms (the stretch that compiles
the cell scoring; not excluded). One seed alone (3,000 steps, same load): tree-10 greedy 3.9 ms, goals 6.4 ms;
box3 greedy 1.5 ms, goals 3.9 ms; so one seed costs about what two do: the time is the scan's serial latency of
small operations (two Adam steps through 5 heads, the sampled scores, the world step), not the multiply-adds. All
are above the 1 ms limit; the goals agent also pays Python's graph search and the cells' scores per stretch.

## Plan scoring and a controller on z (commit 5b87b26, `infogain-plan-steer.log`)

`infogain-plan`: every step, 32 sequences of 8 repeats of one random unit action (repeated, not varying), each
rolled out from z through the heads' mean prediction, scored by the sum of the one-step gains; first action of the
best. `infogain-steer`: infogain-goals' goal rule (λ = mean r / 50), but the recorded path's cells are waypoints and
each step takes, among 32 random unit actions, the one whose mean predicted next z is nearest the next waypoint's
stored z; a waypoint counts when the world is in its cell (later ones skip ahead); path dropped after 10 steps
without reaching one. 2 seeds (0, 1), full horizon (tree-10 21,492, box3 30,000).

| Agent | tree-10 area | tree-10 at 0.1/0.25/0.5/1 | box3 area | box3 at 0.1/0.25/0.5/1 |
|---|---|---|---|---|
| random (4 seeds) | 0.193 ± 0.072 | .084/.135/.222/.280 | 0.218 ± 0.005 | .075/.154/.239/.341 |
| planner (4 seeds) | 0.415 ± 0.009 | .100/.230/.413/.797 | 0.128 ± 0.074 | .039/.081/.135/.211 |
| infogain-greedy | 0.157 ± 0.072 | .088/.135/.177/.192 | 0.216 ± 0.010 | .062/.141/.231/.360 |
| infogain-plan | 0.169 ± 0.009 | .085/.129/.180/.240 | 0.206 ± 0.011 | .057/.124/.219/.346 |
| infogain-goals (replay) | 0.214 ± 0.002 | .092/.179/.232/.320 | 0.211 ± 0.013 | .063/.133/.226/.328 |
| infogain-steer | 0.233 ± 0.014 | .077/.179/.231/.401 | 0.249 ± 0.008 | .067/.157/.267/.420 |

Goals reached / chosen: steer tree-10 754 / 858 (7 dropped), box3 802 / 1,198 (170 dropped); replay was 198 / 858
and 17 / 1,198.

Against random: steer +0.040 on tree-10 (random's spread over seeds is 0.072, so not settled at 2 seeds) and +0.031
on box3 (spreads 0.005 and 0.008), the first information-gain agent clearly above random there. Plan scoring gives
little: +0.012 over greedy on tree-10, −0.010 on box3; summing gains over 8 steps did not move greedy's behaviour
much. Tree-10 stays far below the oracle planner (0.233 against 0.415).

Wall-clock per step, 2 seeds side by side, CPU, compiling stretches apart: plan 4.1 ms (tree-10) and 3.1 ms (box3),
worst stretch 5.9 and 4.0; steer 3.4 ms and 3.4 ms, worst stretch 4.1 and 4.0. Compiling stretches: 51-82 ms per
step for the first, 6.6-6.8 ms for the goals agents' second (cell scoring). Multiply-adds per step and seed: plan's
rollouts 32 × 8 × 27,500 ≈ 7 M on top of learning's 11 M; steer's controller 32 × 27,500 ≈ 0.9 M plus the cells'
scores 7-13 M amortised. All still above the 1 ms limit.

## Card 3: paired seeds on tree-10, and infogain-steer on the learned code (commit 99fb75e)

Seeds now start where the baselines' and the landmark agent's seed of the same index start
(`split(PRNGKey(0), 4)[i]`); earlier runs here used other starts, so their "seeds 0, 1" are not these. `random` here
is a uniform unit action every step in the same harness (its action stream differs from the baselines' and LGE's).
Logs: `infogain-steer-paired.log`, `infogain-steer-layout-oracle.log`, `infogain-steer-learned.log`,
`infogain-steer-untrained.log`, `infogain-steer-learned-rerun.log` (the rerun repeats the first learned layout-02
plain run exactly, area 0.565, and adds the inverse loss).

### (a) tree-10, oracle code, seeds 0-3, 21,492 steps

| Seed | infogain-steer | random | difference |
|---|---|---|---|
| 0 | 0.217 | 0.238 | −0.021 |
| 1 | 0.180 | 0.139 | +0.041 |
| 2 | 0.265 | 0.181 | +0.084 |
| 3 | 0.288 | 0.155 | +0.133 |
| mean | 0.238 ± 0.042 | 0.178 ± 0.038 | +0.059 (3 of 4 seeds above) |

Coverage at 0.1/0.25/0.5/1 of the horizon: steer .097/.165/.250/.358, random .091/.143/.167/.274. Goals 1,716,
reached 1,516, dropped 2. Above random on average, not in every seed; the planner on true cells covers 0.415.

### (b) infogain-steer on the learned code, seeds 0-1

The code is `coverage_learned`'s inverse + forward code at the cheap setting (width 16, batch 32, one gradient step a
step, LATENT 8), trained online; its action classes are the nearest of the 26 sampled actions to each sphere action
taken. The memory of cells and transitions stays the oracle's (true cells): only the score, the heads and the
controller read φ. "untrained" is the same φ never trained.

| Bed (seeds 0-1) | steer, oracle code | steer, learned code | steer, untrained code | landmark agent (lge.md) | LGE random (lge.md) | random |
|---|---|---|---|---|---|---|
| layout-02 plain | 0.427 (0.448, 0.407) | 0.565 (0.583, 0.546) | 0.525 (0.557, 0.493) | 0.200 | 0.395 | 0.335 (0.328, 0.342) here; 0.328 in lge.md |
| layout-02 sprite | — | 0.567 (0.515, 0.619) | 0.382 (0.444, 0.321) | 0.177 | 0.380 | 0.328 |
| tree-10 plain | 0.199 (0.217, 0.180) | 0.287 (0.247, 0.328) | not run | 0.147 | 0.219 | 0.189 (0.238, 0.139) here; 0.144 in lge.md |

Goals reached / chosen: layout-02 oracle 241 / 292; learned plain 222 / 292, sprite 108 / 292 (157 dropped);
untrained plain 262 / 292, sprite 19 / 292 (254 dropped); tree-10 learned 544 / 858 (239 dropped), oracle (seeds
0-3) 1,516 / 1,716. Coverage at the end: layout-02 learned plain 0.797, sprite 0.828, oracle 0.720.

Findings:
- The learned code beats the oracle code: +0.14 on layout-02 plain and +0.09 on tree-10 plain, in each seed. The
  code is hardly trained in the inverse sense (final inverse loss 3.24 against chance 3.26, as in lge.md), and the
  untrained code alone already gives 0.525 on layout-02 plain. So the oracle code is not an upper bound for this
  agent: an 8-D random nonlinear embedding of the position serves the ensemble better than the position scaled to
  [−1, 1] (2-D, a step about 0.07, σ floor 0.01). Likely the gain's scale: it sums over 8 coordinates instead of 2,
  and the heads' disagreement on a smooth 2-D map is small next to a fixed σ floor. Not tested.
- On the sprite screen, training the code matters: 0.567 learned against 0.382 untrained; with the untrained code the
  controller reaches 19 of 292 goals (its codes are mostly the sprite's noise).
- Caveat: the memory is the oracle's (true cells and their transitions), which the landmark agent and LGE do not
  have; the comparison with them credits the agent with a perfect map. The fair next check replaces the cells with
  landmarks of φ.

Time per step, 2 seeds side by side, compiling stretches apart: learned layout-02 3.4-4.1 ms (worst stretch 4.6-6.6),
tree-10 4.5 ms (worst 14.5); untrained 2.6-2.7 ms; oracle layout-02 2.2 ms; random 1.8 ms (layout-02), 2.9 ms
(tree-10, 4 seeds); steer on tree-10 4 seeds 5.2 ms (worst 18.9). First stretch (compile) 70-122 ms per step. All
above the 1 ms limit.

## Card 4: landmarks of φ in place of the true cells, and fixed embeddings of the position (commit 431964b)

Logs `infogain-steer-landmarks.log`, `infogain-steer-embedded.log`. Seeds 0-1 (the baselines' starts), full horizon
(layout-02 7,344, tree-10 21,492). Time per stretch now includes the memory's updates (landmark assignment and
rebuilds every 250 steps).

### 1. infogain-steer with landmarks of the learned code (no true cells anywhere in the agent)

Memory: `coverage_learned.Map` over φ's codes (radius = median code step, rebuilt every 250 steps, new landmarks
between rebuilds); goal score at each landmark's own screen by the current φ; waypoints = the landmarks' current
codes along the fewest walked landmark transitions; a waypoint counts within the landmark radius. Code: cheap setting,
trained online.

| Bed (seeds 0-1) | steer, landmarks of φ | steer, true cells, φ (card 3) | landmark agent (lge.md) | LGE random (lge.md) | random (this harness) |
|---|---|---|---|---|---|
| layout-02 plain | 0.590 (0.593, 0.587) | 0.565 | 0.200 | 0.395 | 0.335 |
| layout-02 sprite | 0.552 (0.533, 0.571) | 0.567 | 0.177 | 0.380 | 0.335 (random does not see the screen) |
| tree-10 plain | 0.311 (0.365, 0.256) | 0.287 | 0.147 | 0.219 | 0.189 |

Goals reached / chosen: layout-02 plain 229 / 292, sprite 103 / 292 (161 dropped), tree-10 610 / 858 (49 dropped).
Coverage at the end: 0.841, 0.884, 0.432. Final inverse loss 3.06-3.27 (chance 3.26).

Replacing the true cells by φ's landmarks costs nothing here (−0.015 to +0.025). The agent stays well above LGE,
the landmark agent and random on all three beds at 2 seeds; on tree-10 it is below the planner on true cells
(0.415) and its seeds spread (0.365, 0.256).

Time per step, 2 seeds together, compiling stretches apart: layout-02 7.8-8.1 ms (worst stretch 28-82 ms, the
rebuilds), tree-10 11.7 ms (worst 77 ms; late in the run about 40 ms per step as the rebuild over the whole play
grows). The map is Python (`Map.rebuild` over every screen); far above 1 ms.

### 2. Scale test: fixed 8-D embeddings of the true position (true-cell memory, as the oracle runs)

| Code (seeds 0-1) | layout-02 | tree-10 | goals reached, layout-02 / tree-10 |
|---|---|---|---|
| raw position, 2-D (card 3) | 0.427 (0.448, 0.407) | 0.199 (0.217, 0.180) | 241 / 292, — |
| linear 8-D, W p | 0.497 (0.471, 0.522) | 0.251 (0.334, 0.168) | 247 / 292, 762 / 858 |
| tanh 8-D, tanh(W p + c) | 0.573 (0.577, 0.569) | 0.371 (0.358, 0.384) | 262 / 292, 741 / 858 |
| learned φ, 8-D (card 3) | 0.565 | 0.287 | 222 / 292, 544 / 858 |
| untrained φ, 8-D (card 3) | 0.525 | not run | 262 / 292, — |

(W normal, standard deviation 2; c uniform on [−1, 1]; drawn once.)

The embedding explains learned > oracle, and more: a fixed tanh embedding beats the learned code on tree-10 (0.371
against 0.287) and ties it on layout-02. Most of the gain is the nonlinearity, some the dimension and scale: the
linear 8-D map gets +0.07 / +0.05 over the raw position, tanh +0.15 / +0.17. On tree-10 the tanh embedding comes
within 0.04 of the planner on true cells (0.415). So the ensemble's score depends strongly on how the position is
coordinatised; a nonlinear code with more dimensions than the state lets the heads disagree more usefully. Which
property matters (curvature, local scale, dimension) is not separated.

Time per step (true cells): tanh 4.1 ms (layout-02) and 5.7 ms (tree-10), linear 3.6 and 3.8 ms; worst stretches
5-13 ms.

## Card 5: outside the maze, tanh features of φ for the heads, tree-10 seeds 2-3 (commit 4d9bbe3)

Logs `infogain-c5-box3.log`, `infogain-c5-momentum.log` (also random on box3 and momentum), `infogain-c5-tanh.log`,
`infogain-c5-tree-seeds23.log`, `baselines-16d-momentum.log` (random and planner, 4 seeds). Agent: infogain-steer with
landmarks of the learned code (card 4's setting); random in the same harness, same starts. Full horizons.

### 1. Outside the maze

| Bed | steer, landmarks of φ (seeds 0-1) | random, paired (seeds 0-1) | planner on true cells (4 seeds) | random (4 seeds, baselines) |
|---|---|---|---|---|
| box3 (30,000 steps) | 0.233 (0.215, 0.251) | 0.207 (0.202, 0.211) | 0.128 ± 0.074 | 0.218 ± 0.005 |
| layout-02-momentum (7,344) | 0.561 (0.618, 0.505) | 0.632 (0.644, 0.621) | 0.425 ± 0.134 | 0.622 ± 0.009 |

Coverage at 0.1/0.25/0.5/1: box3 steer .075/.151/.254/.383, random .068/.134/.225/.323; momentum steer
.246/.448/.610/.803, random .263/.496/.706/.886.
Goals reached / chosen: box3 769 / 1,198 (186 dropped); momentum 19 / 292 (96 dropped).

- box3: above random in both seeds (+0.013, +0.040), far above the planner. Small margin.
- Momentum: below random in both seeds (−0.026, −0.116). The controller almost never reaches its waypoints (19 of
  292): steering by the predicted next code toward a landmark does not work when the velocity carries the agent on
  (a one-step greedy choice cannot brake). Random play is strong here (0.632), the planner weak (0.425).

### 2. Heads on tanh features of φ (8 → 16, W normal sd 1, c uniform on [−1, 1]; landmarks on φ itself)

| Bed (seeds 0-1) | φ (card 4) | tanh(W φ + c) |
|---|---|---|
| layout-02 sprite | 0.552 (0.533, 0.571) | 0.459 (0.551, 0.367) |
| tree-10 plain | 0.311 (0.365, 0.256) | 0.250 (0.265, 0.235) |

Goals reached: sprite 124 / 292 (137 dropped), tree-10 250 / 858 (380 dropped, against 610 / 858 on φ). Worse on
both: the fixed tanh features did not carry over from the true position to the learned code. The controller reaches
far fewer waypoints (it steers in feature space toward targets while arrival is judged on φ; a mismatch of the two
scales is the likely cause, not tested). Not a default.

### 3. tree-10, steer with landmarks of φ, seeds 0-3, paired with random

| Seed | steer, landmarks of φ | random | difference |
|---|---|---|---|
| 0 | 0.365 | 0.238 | +0.127 |
| 1 | 0.256 | 0.139 | +0.117 |
| 2 | 0.292 | 0.181 | +0.111 |
| 3 | 0.323 | 0.155 | +0.168 |
| mean | 0.309 | 0.178 | +0.131, all 4 seeds above |

Seeds 2-3: goals 624 / 858 reached (40 dropped). Planner on true cells 0.415.

### Time per step (2 seeds together, compiling stretches apart)

box3 19.1 ms mean, worst stretch 141 ms (late in the run about 137 ms per step: the landmark rebuild over 30,000
screens and thousands of landmarks); momentum 16.7 ms (worst 124); tanh features 8.6-11.0 ms (worst 79-102); tree-10
seeds 2-3 13.0 ms (worst 81); random 2.3-2.4 ms. The landmark map's full rebuild in Python dominates.

## Card 6: a multi-step controller, and the regressed inverse code (commit 003e3d8)

Logs `infogain-c6-reach.log`, `infogain-c6-reach-box3.log`, `infogain-c6-regressed.log`,
`infogain-c6-momentum-cells.log`. Seeds 0-1, full horizons, landmarks of the learned code unless stated; random
paired by start (cards 3 and 5).

`infogain-reach`: toward the next waypoint, each step, 32 sequences of 5 steps: a random unit action held for k
steps (k uniform on 1-4), then for half of them its reverse (to brake or turn back) and for the other half another
random unit action; each rolled out through the heads' mean prediction; score = the nearest the rollout comes to the
waypoint at any of its 5 steps (min over the rollout); act by the first action of the best; replanned every step.

### 1. Multi-step controller

| Bed | steer (one step) | reach (5-step rollouts) | random, paired | goals reached, steer → reach |
|---|---|---|---|---|
| layout-02-momentum | 0.561 (0.618, 0.505) | 0.604 (0.615, 0.592) | 0.632 (0.644, 0.621) | 19 → 20 of 292 |
| tree-10 | 0.311 (0.365, 0.256) | 0.318 (0.303, 0.333) | 0.189 (0.238, 0.139) | 610 → 516 of 858 |
| box3 | 0.233 (0.215, 0.251) | 0.248 (0.248, 0.248) | 0.207 (0.202, 0.211) | 769 → 562 of 1,198 |

Momentum, true cells as memory and oracle code (arrival = being in the waypoint's cell, so the velocity plays no
part in arriving): steer 0.530 (0.560, 0.501), goals 43 / 292; reach 0.542 (0.528, 0.556), goals 24 / 292.

- On momentum the rollouts raise the area (+0.043) but do not reach goals any better (20 of 292), and stay below
  random (−0.028). Even with true cells, where arriving needs no matching velocity, both controllers reach under
  15 % of their goals: the landmarks' velocity is not the main cause. The heads' mean rollouts on this world do not
  give a usable controller; whether they predict the velocity's carry badly, or 5 steps are too few, is not
  separated.
- On tree-10 and box3 the rollouts cost nothing (0.318 against 0.311; 0.248 against 0.233, +0.041 over random),
  with fewer goals reached (516 against 610; 562 against 769).

### 2. Regressed inverse head under steer (landmarks of φ, classifier code from card 4 as the reference)

| Bed (seeds 0-1) | classifier code | regressed code | goals reached, classifier → regressed |
|---|---|---|---|
| layout-02 sprite | 0.552 (0.533, 0.571) | 0.600 (0.552, 0.648) | 103 → 164 of 292 |
| tree-10 plain | 0.311 (0.365, 0.256) | 0.275 (0.285, 0.265) | 610 → 655 of 858 |

Final inverse squared error 0.95-0.98 (chance 1, the actions being unit vectors): the regressed head also learns
little online at the cheap setting. On the sprite screen the regressed code is better (+0.048, and 61 more goals
reached), on tree-10 plain worse in area (−0.036) though it reaches more goals; at 2 seeds and these spreads, no
clear difference.

### Time per step (2 seeds together, compiling stretches apart)

reach: momentum 16.0 ms (worst stretch 123), tree-10 14.2 ms (worst 87), box3 23.5 ms (worst 171); regressed steer: sprite 5.6 ms (worst 20),
tree-10 11.6 ms (worst 78); oracle-cell momentum runs 3.7-4.5 ms. The rollouts add about 1-2 ms over steer; the
landmark rebuilds still dominate.

## Card 7: why steering fails under momentum, and regressed against classifier at 4 seeds (commit a542fd0)

### 1. Momentum: heads, code or horizon?

Probe `infogain_rollouts.py` (log `infogain-c7-rollouts.log`): 7,000 steps of random unit actions through the map,
the heads and code learning as in the agents; on the last 2,000 steps, the heads' mean rolled out k steps with the
actions taken, against the true code k steps later (both by the final code). Errors in squared one-step moves of the
code; "stay" = predicting no change. Seeds 0-1.

| World, code | k = 1 | k = 2 | k = 5 | k = 10 | velocity from code, R² |
|---|---|---|---|---|---|
| layout-02, oracle | 0.05 / 1.0 | 0.11 / 2.0 | 0.33 / 4.6 | 0.74 / 8.5 | — |
| layout-02, learned | 0.04 / 1.0 | 0.09 / 1.9 | 0.24 / 4.4 | 0.52 / 8.2 | — |
| momentum, oracle | 0.28 / 1.0 | 0.57 / 2.2 | 1.22 / 6.0 | 2.13 / 11.8 | 1.000 |
| momentum, learned | 0.08 / 1.0 | 0.23 / 3.2 | 1.23 / 16.4 | 5.37 / 52.2 | 0.887, 0.984 |

(heads / stay, mean of seeds 0-1.) The heads predict 5 and 10 steps ahead at 7-20 % of the no-change error on both
worlds, momentum included; the learned code holds the velocity (linear R² 0.89-0.98). So neither the heads nor the
code's content is what breaks the controller.

Controller variants on momentum, oracle code, true cells as memory, seeds 0-1 (log
`infogain-c7-momentum-horizon.log`; one-off runs from `python -c` with module constants changed):

| Variant | area | goals reached / dropped of 292 |
|---|---|---|
| reach, 5-step rollouts, LOST 10 (card 6) | 0.542 | 24 / 231 |
| reach, 5-step rollouts, LOST 30 | 0.538 | 42 / 186 |
| reach, 10-step rollouts, LOST 20 | 0.560 | 51 / 192 |
| reach, 10-step rollouts, LOST 20, distance on the position coordinates only (diagnostic) | 0.562 | 159 / 8 |
| random (paired) | 0.632 | — |

Decision: the code as a target. The waypoint is the code stored for a cell, velocity included, and the controller
minimises the distance to all of it: it tries to arrive at the velocity the cell was first seen with, which it
rarely can. Measuring the distance on the position alone triples the goals reached (159 against 51) and drops
almost none. A longer horizon helps a little (51 against 24). The position-only distance is a diagnostic only (it
uses which coordinates are the velocity, which the agent may not know). An agent-side remedy has to make the goal
ignore what the agent cannot hold, e.g. a distance read through what the actions control (the inverse head's
metric), or a goal as a set of codes rather than one.

Reaching goals does not raise the area here: 0.562 with 159 goals reached against 0.560 with 51, both below random
(0.632) on this bed, where random play under momentum already covers well. (The 0.560 and 0.562 runs show the same
area for both seeds to three decimals; not checked further.)

### 2. Regressed against classifier inverse head under steer with landmarks, seeds 0-3

Seeds 2-3 in `infogain-c7-sprite.log` (with random on layout-02 seeds 2-3) and `infogain-c7-tree.log`; seeds 0-1
from cards 4 and 6; tree-10 classifier seeds 2-3 from card 5.

| Bed, seed | classifier | regressed | difference | random |
|---|---|---|---|---|
| layout-02 sprite, 0 | 0.533 | 0.552 | +0.019 | 0.328 |
| 1 | 0.571 | 0.648 | +0.077 | 0.342 |
| 2 | 0.416 | 0.584 | +0.168 | 0.424 |
| 3 | 0.504 | 0.500 | −0.004 | 0.292 |
| mean | 0.506 | 0.571 | +0.065 (3 of 4) | 0.347 |
| tree-10 plain, 0 | 0.365 | 0.285 | −0.080 | 0.238 |
| 1 | 0.256 | 0.265 | +0.009 | 0.139 |
| 2 | 0.292 | 0.321 | +0.029 | 0.181 |
| 3 | 0.323 | 0.349 | +0.026 | 0.155 |
| mean | 0.309 | 0.305 | −0.004 (3 of 4 above) | 0.178 |

Goals reached, classifier → regressed: sprite 228 → 298 of 584, tree-10 1,234 → 1,292 of 1,716. The regressed head
helps on the sprite screen (+0.065, more goals reached) and is level on tree-10 plain (one seed −0.08, three
slightly above). Both are above random in every seed on both beds. Final inverse squared error 0.97-0.99 (chance 1).
Time per step, seeds 2-3: sprite 5.8-6.1 ms (worst stretch 25-27), tree-10 regressed 12.7 ms (worst 121).

## Card 8: seeding check, and goals that do not chase what the agent cannot hold (commits 171d0be, 9e1d9bd)

### 1. The momentum runs with the same area per seed: not a fault

Rerun of `infogain-reach`, oracle code, true cells, rollouts 10, give up 20, seeds 0-1: areas 0.56026 and 0.56047,
and the two seeds' coverage curves differ at 99.5 % of steps (largest gap 0.040). The seeds differ; the areas agree
to three decimals by chance. No change made.

### 2. Goals on layout-02-momentum (regressed code, infogain-reach, rollouts 10, give up 20, seeds 0-1)

Goal variants (`--goal`): point (one stored code per waypoint, as before); inverse (steering distance, arrival and
radius in the inverse head's metric, `coverage_learned.inverse_metric`; radius rescaled by the median code step in
that metric over the plain one, last 1,000 steps); set (a waypoint = up to 16 screens assigned to its landmark, its
own first; steer toward the nearest member, reached within the radius of any); heads (point, plus the waypoint
headed for counts as reached where the heads predict one of 32 sampled actions brings the code within the radius).
Logs `infogain-c8-momentum-*.log`.

| Memory, goal | area (per seed) | goals reached / dropped of 292 |
|---|---|---|
| landmarks of φ, point | 0.615 (0.610, 0.620) | 35 / 75 |
| landmarks of φ, inverse metric | 0.604 (0.591, 0.617) | 25 / 84 |
| landmarks of φ, set of members | 0.605 (0.595, 0.615) | 52 / 59 |
| landmarks of φ, heads' view | 0.604 (0.590, 0.618) | 55 / 44 |
| true cells, point | 0.620 (0.634, 0.607) | 84 / 120 |
| true cells, inverse metric | 0.594 (0.608, 0.580) | 69 / 143 |
| reference: oracle code, true cells, point (card 7) | 0.560 | 51 / 192 |
| reference: oracle code, position-only distance (diagnostic, card 7) | 0.562 | 159 / 8 |
| random, paired | 0.632 (0.644, 0.621) | — |

- None of the agent-side goals comes near the diagnostic's 159 goals. Sets of members and the heads' view reach a
  little more than one point (52 and 55 against 35) and drop fewer; the inverse head's metric reaches fewer (25 and
  69) — at the cheap setting the inverse head is near chance (squared error ≈ 1.0), so its metric carries little.
- Areas are level (0.594-0.620) and all below random (0.632). The regressed code itself does better than the oracle
  code here (0.615-0.620 against 0.560), as on the other beds.
- So on momentum, reaching goals is not what limits the area, and no agent-side goal tried fixes reaching either.

### 3. Point against set on the maze beds (regressed code, landmarks, infogain-reach, rollouts 10, give up 20, seeds 0-1)

| Bed | point | set | goals reached, point → set | steer (one step), regressed, point (cards 6-7) | random |
|---|---|---|---|---|---|
| layout-02 sprite | 0.545 (0.533, 0.557) | 0.534 (0.543, 0.526) | 122 → 158 of 292 | 0.600 | 0.335 |
| tree-10 plain | 0.240 (0.176, 0.303) | 0.293 (0.292, 0.294) | 600 → 524 of 858 | 0.275 | 0.189 |

Logs `infogain-c8-layout-02-*.log`, `infogain-c8-tree-10-*.log`. The set goal costs nothing against the point goal
(−0.011 on sprite, +0.053 on tree-10, within the seeds' spread there). The 10-step rollout controller itself costs
against one-step steer on these beds (sprite 0.545 against 0.600, tree-10 0.240 against 0.275 at the point goal).

Time per step, 2 seeds together, compiling stretches apart: momentum landmarks 18-19 ms (worst stretch 92-113),
momentum true cells 6.7-7.5 ms, sprite 11.8-12.4 ms (worst 31), tree-10 13.0-14.1 ms (worst 55-60).

## Card 9: what limits momentum, and box3 at 4 seeds (commit c91aae9)

### 1. Places against mechanics on layout-02-momentum (seeds 0-1; `infogain_momentum_split.py`, log `infogain-c9-momentum-split.log`)

Places are at most 272 / 2,448 = 0.111 of the parts; the rest are (cell, world bin) mechanics.

| Agent | area | places part | mechanics part | places at 0.1/0.25/0.5/1 | mechanics at 0.1/0.25/0.5/1 | steps faster than random's median | pressed against a wall |
|---|---|---|---|---|---|---|---|
| random | 0.632 | 0.100 | 0.533 | .070/.102/.110/.111 | .194/.394/.596/.775 | 0.50 | 0.00 |
| steer, landmarks, regressed code | 0.596 | 0.096 | 0.500 | .062/.092/.106/.110 | .197/.367/.556/.728 | 0.62 | 0.01 |
| planner on true cells (4-seed run, seeds 0-1 shown) | 0.474 | 0.072 | 0.402 | .029/.058/.084/.101 | .127/.277/.445/.632 | — | — |

Diagnosis: under momentum every agent sees almost all places early (random by a quarter of the horizon, steer by
half), so the area is decided by the mechanics, the eight world-action directions tried in each cell. Random's lead
over steer is almost all mechanics (0.533 against 0.500; places 0.100 against 0.096), equal at the first tenth and
growing to 0.047 at the end: random keeps drawing every direction in every cell, while steer's actions are chosen
by the gain and by steering toward waypoints, which repeats directions, and it moves faster (62 % of steps above
random's median speed against 50 %), so it spends fewer steps in each cell to try them. Wall contact plays no part
(at most 1 % of steps). The goals and the reaching worked on in cards 6-8 aim at places, which are not what is
missing here; what is missing is the variety of actions within places already reached. The planner, which tries the
untried (cell, bin) pairs but needs many steps to get anywhere under momentum, is worse still on both parts. No
one-line fix is obvious; a candidate is a score that counts the world bins the gain cannot see (the heads score the
next code, and two different world actions from the same cell may lead to codes the heads predict equally well).

### 2. box3, steer with landmarks of the regressed code, seeds 0-3, paired with random (30,000 steps)

Logs `infogain-c9-box3-regressed01.log` (seeds 0-1), `infogain-c9-box3.log` (seeds 2-3 and random 2-3); random
seeds 0-1 from card 5.

| Seed | steer, regressed code | random | difference |
|---|---|---|---|
| 0 | 0.266 | 0.202 | +0.064 |
| 1 | 0.254 | 0.211 | +0.043 |
| 2 | 0.249 | 0.197 | +0.052 |
| 3 | 0.239 | 0.262 | −0.023 |
| mean | 0.252 | 0.218 | +0.034 (3 of 4 above) |

Goals reached: seeds 0-1 764 / 1,198, seeds 2-3 803 / 1,198. The classifier code's seeds 0-1 (card 5) were 0.215
and 0.251. Planner on true cells 0.128. Time per step, 2 seeds together: 26.3 ms mean, worst stretch 253-271 ms (the
landmark rebuilds over 30,000 screens); random 1.6 ms.

## Card 10: a score for which way an action goes, beside the gain (commit 4b69a45)

`--novelty` (in the acting on the score only, not in steering): each of the 16 sampled actions scores its
information gain over the mean gain of the 16, plus the novelty of the code displacement the heads predict for it:
the distance to the nearest displacement z' − z recorded from a code within the typical code step of z (an
exponential average of step lengths, rate 0.01; all of the play's steps, codes as computed when recorded), over that
step, capped at 1 (1 where nothing was recorded near z). Both terms are about 1 for an ordinary action, so they
weigh equally; no tuning. "Per landmark" is taken as "within one code step of here", which needs no landmark on the
device. Agent: infogain-steer, landmarks of the regressed code, seeds as stated; references are the same agent
without novelty (cards 6-9) and random paired by start. Logs `infogain-c10-*.log`; the momentum split from
`infogain_momentum_split.py --novelty` (the run here used the same calls from a one-off file).

| Bed | steer + move novelty | steer (no novelty) | random |
|---|---|---|---|
| layout-02-momentum, seeds 0-1 | 0.625 (0.622, 0.628) | 0.596 (0.591, 0.601) | 0.632 (0.644, 0.621) |
| layout-02 sprite, seeds 0-3 | 0.463 (0.567, 0.364, 0.486, 0.433) | 0.571 (0.552, 0.648, 0.584, 0.500) | 0.347 |
| tree-10 plain, seeds 0-3 | 0.350 (0.376, 0.385, 0.351, 0.289) | 0.305 (0.285, 0.265, 0.321, 0.349) | 0.178 |
| box3, seeds 0-1 | 0.244 (0.246, 0.242) | 0.260 (0.266, 0.254) | 0.207 (0.202, 0.211) |

Momentum split: area 0.625 = places 0.098 + mechanics 0.527 (steer 0.096 + 0.500, random 0.100 + 0.533); mechanics at
0.1/0.25/0.5/1 of the horizon .184/.387/.594/.763 (steer .197/.367/.556/.728, random .194/.394/.596/.775); mean speed
0.531, pressed 1 %. Goals reached: momentum 23 / 292, sprite 172 + 183 of 584, tree-10 699 + 688 of 1,716, box3
854 / 1,198.

- Momentum: the novelty closes most of the gap to random (0.625 against 0.596 and 0.632), all of it in the mechanics
  (0.527 against 0.500; random 0.533), as card 9's diagnosis predicted. Paired with random: −0.022, +0.007.
- tree-10 plain: a gain, 0.350 against 0.305 over 4 seeds (+0.091, +0.120, +0.030, −0.060), with more goals reached;
  seeds 0-1 alone looked larger (0.381 against 0.275).
- box3: a small loss, 0.244 against 0.260 (−0.020, −0.012), still above random (+0.044, +0.031).
- layout-02 sprite: a loss, 0.463 against 0.571 over 4 seeds (−0.108; one seed +0.015, three −0.07 to −0.28). On the
  sprite screen a step that stays has a code that moves by a large share of a step (the noise found in item 0 of the
  decoder README), so the displacements recorded near z are noise as much as moves, and the novelty rewards actions
  for noise. Not tested.
- So the move novelty helps where the code is clean and the actions' variety is what is missing (momentum, the
  tree), costs a little on box3 and clearly on the noisy sprite screen. Not a default as it stands; with a code
  whose stayed steps do not move (or novelty measured in the inverse head's metric once that head learns) it may be.

Time per step, 2 seeds together, compiling stretches apart: momentum 18.8 ms (worst stretch 78), sprite 5.0-12.2 ms
(worst 15-30), tree-10 11.8-15.4 ms (worst 70-74), box3 24.0 ms (worst 214). The novelty's search over all recorded
steps adds little next to the landmark rebuilds.

## Card 11: making the move novelty robust to screen noise (commits b2a613d, 53b695c)

Variants of card 10's move novelty (`--novelty here`):
- `landmark` (a): displacements recorded and predicted from the code of the landmark nearest the step's start
  (z' − c_L), compared with those recorded from the same landmark (anchors within half the landmark radius), on the
  landmark radius as the scale; the landmark codes and radius are handed to the device each stretch.
- `floor` (b, agent-computable): as `here`, less a floor: the running average (rate 0.01) of |z' − heads' mean
  prediction|, what the heads do not predict of a step's code change (on the sprite screen mostly the code's
  jitter); a displacement that differs from recorded ones by less than the floor is not novel.

Agent: steer, landmarks of the regressed code. Logs `infogain-c11-*.log`.

| Bed | no novelty | here (card 10) | landmark | floor | random |
|---|---|---|---|---|---|
| layout-02 sprite, seeds 0-3 | 0.571 (0.552, 0.648, 0.584, 0.500) | 0.463 (0.567, 0.364, 0.486, 0.433) | 0.511 (0.578, 0.473, 0.437, 0.555) | 0.514 (0.462, 0.618, 0.381, 0.596) | 0.347 |
| layout-02-momentum, seeds 0-1 | 0.596 | 0.625 | 0.611 (0.601, 0.622) | 0.620 (0.621, 0.619) | 0.632 |
| tree-10 plain, seeds 0-1 | 0.275 (0.285, 0.265) | 0.381 (0.376, 0.385) | 0.285 (0.299, 0.271) | 0.252 (0.281, 0.222) | 0.189 |
| box3, seeds 0-1 | 0.260 (0.266, 0.254) | 0.244 (0.246, 0.242) | 0.268 (0.269, 0.267) | 0.269 (0.278, 0.260) | 0.207 |

Momentum split (places + mechanics): no novelty 0.096 + 0.500; here 0.098 + 0.527; landmark 0.098 + 0.514; floor
0.098 + 0.521; random 0.100 + 0.533. Goals reached on sprite (of 584): landmark 268, floor 254 (here 355, none 298);
momentum (of 292): landmark 38, floor 30.

Both variants halve the sprite loss of card 10 (−0.060 and −0.057 against −0.108, over 4 seeds) and keep most of the
momentum gain (+0.015 and +0.024 against +0.029), but neither removes the sprite loss: per seed they still range from
−0.20 to +0.10 against no novelty. Robust to the noise they are not. And both lose card 10's gain on tree-10 plain
(0.285 and 0.252 against 0.381 for `here`, 0.275 without novelty): the landmark anchor is too coarse there (a whole
landmark's displacements count as one place's), and the floor, set by what the heads do not predict on a maze
where walls stop moves, swallows the differences between directions. On box3 both variants are a little above no novelty
(landmark 0.268, floor 0.269, against 0.260 without and 0.244 for `here`). No variant is better than no novelty on all four beds; `here` is
the best on momentum and tree-10, none is the best on the sprite screen.

Goals reached: tree-10 landmark 656 / 858, floor 637 / 858; box3 landmark 723 / 1,198, floor 738 / 1,198. Time per
step, 2 seeds together, compiling stretches apart: landmark variant 17-33 ms (worst stretch up to 233 ms; the
nearest-landmark search over all landmark codes each step adds to the rebuilds), floor 11-25 ms (worst up to 145).

## Card 12: the maze as a picture (commit b22db17)

Steer with landmarks of the regressed code, no novelty, layout-02 `picture-agent` and `picture-walls` screens,
seeds 0-1, 7,344 steps; `--encoder mlp` (the screen as a vector) and `--encoder conv` (`picture_encoder`, finding
525), both at the cheap width 16. Logs `infogain-c12-*.log`. Random (paired, seeds 0-1) 0.335; layout-02 plain
(card 4, learned code, landmarks) 0.590.

| Screen, encoder | area (per seed) | coverage at 0.1/0.25/0.5/1 | goals reached / dropped of 292 | ms per step |
|---|---|---|---|---|
| picture-agent, MLP | 0.544 (0.568, 0.519) | .201/.398/.586/.859 | 74 / 193 | 19.8 (worst stretch 40) |
| picture-walls, MLP | 0.538 (0.562, 0.513) | .218/.366/.556/.807 | 42 / 208 | 19.7 (worst 38) |
| plain, MLP (card 4) | 0.590 (0.593, 0.587) | .230/.415/.691/.841 | 229 / 3 | 8.1 |

With the MLP encoder the picture screens lose 0.05 against the plain screen and stay far above random (+0.21). The
controller reaches few goals on them (42-74 of 292, most dropped): steering on a code of a picture where one pixel
moves per step is harder than on the plain screen's position; the coverage comes mostly from acting on the score.

The conv encoder runs at about 1.47 s per step (2 seeds together, after the first stretch's 2 s of compiling): the
heads train on the play's screens read through the current code (2 Adam steps × 5 heads × 64 transitions × 2 screens
= 1,280 conv passes per seed and step), which is cheap with the MLP and not with the conv net on the CPU. The full
horizon (7,344 steps) takes about 3 hours; the reading below is at step 1,050 (seeds 0-1 mean, from the live
records). The two conv runs were still going at 04:53 (stopping them was refused by the permission check); their
logs `infogain-c12-picture-*-conv.log` get the full areas if they finish.

| Agent | step 550 | step 1,050 |
|---|---|---|
| steer, picture-agent, conv | 0.186 | 0.324 |
| steer, picture-walls, conv | 0.179 | 0.314 |
| steer, picture-agent, MLP | 0.152 | 0.268 |
| steer, picture-walls, MLP | 0.167 | 0.282 |
| steer, plain, MLP (card 4) | 0.178 | 0.293 |
| random (seeds 0-1) | 0.164 | 0.212 |

Early in the play the conv encoder covers more than the MLP on both picture screens (+0.03 to +0.06 at step 1,050)
and more than the plain screen; whether it keeps that over the horizon is open. To finish such runs within the
budget, the heads should train on stored codes refreshed now and then (as the landmarks are), not on screens
re-encoded at every Adam step.
