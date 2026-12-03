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
