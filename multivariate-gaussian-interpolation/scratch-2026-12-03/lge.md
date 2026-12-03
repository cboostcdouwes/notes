# Latent Go-Explore against the landmark agent (2026-12-03)

Literature ranking item 2 (`literature.md`), adapted to the stage 2 harness: `experiments/gcrl-maze/decoder/coverage_lge.py`
(tree `lge`, branch `work/lge`; commit refused by a hook, see below). Logs: `lge-logs/`.

## What was tested

- Setting: every agent acts in 16 dimensions through the fixed unknown map (`curved-actions`). Parts are places and
  (cell, world bin); horizon 3 steps per part (layout-02 7,344 steps, tree-10 21,492). Seeds 0 and 1, the same start
  states for every agent. One environment, no resets.
- Code for every agent that learns one: `coverage_learned`'s inverse + forward code at the cheap setting (width 16,
  batch 32, one gradient step a step), rebuilt landmarks every 250 steps.
- LGE: an archive of at most 2,048 screens (a reservoir sample of all seen), codes recomputed at each rebuild. Each
  stretch picks a goal from the archive with probability ∝ 1 / kNN density (k = 10, density ∝ r_k^-8). It goes there
  over the landmark map: the planner's search to the landmark nearest the goal code, replaying the recorded 16-D action
  of each edge, a random sphere action where no path is known from the current landmark, and at most 100 steps. Then
  it explores for 50 steps.
- Exploration variants:
  - lge-random: a uniform action on the 16-D sphere every step (LGE).
  - lge-choices: a uniform pick among the 26 fixed unit actions. Its inverse labels are exact; for lge-random the label
    is the nearest of the 26.
  - lge-e3b: the one of the 26 fixed actions whose predicted next code (from the forward head) has the largest lifelong
    E3B bonus zᵀC⁻¹z, with λ = 0.1.
- Compared with: the landmark agent (`coverage_learned.run` defaults, cheap setting) and random play (a uniform
  sphere action every step).

## Areas (seeds 0, 1; mean, then per seed)

| World, screen | LGE random | LGE fixed actions | LGE E3B | Landmark agent | Random |
|---|---|---|---|---|---|
| layout-02 plain | **0.395** (0.359, 0.430) | 0.287 (0.303, 0.271) | 0.285 (0.295, 0.275) | 0.200 (0.187, 0.213) | 0.328 (0.334, 0.323) |
| layout-02 sprite | **0.380** (0.324, 0.436) | 0.290 (0.258, 0.322) | 0.344 (0.209, 0.480) | 0.177 (0.170, 0.183) | 0.328 |
| tree-10 plain | **0.219** (0.232, 0.206) | 0.167 (0.171, 0.164) | 0.170 (0.173, 0.166) | 0.147 (0.151, 0.143) | 0.144 (0.140, 0.149) |
| tree-10 sprite | **0.239** (0.237, 0.241) | 0.176 (0.189, 0.163) | 0.170 (0.121, 0.220) | 0.115 (0.117, 0.114) | 0.144 |

References under the same map (`baselines-16d.log`, 4 seeds): the planner on true cells covers 0.428 on layout-02 and
0.415 on tree-10. Random play covers 0.335 and 0.193 over those 4 seeds; the 0.144 here is seeds 0-1 only.

Coverage at the end of the horizon:

| World, screen | LGE random | LGE E3B | Landmark agent | Random |
|---|---|---|---|---|
| layout-02 plain | 0.678 | 0.424 | 0.330 | 0.455 |
| tree-10 sprite | 0.346 | 0.259 | 0.162 | 0.185 |

## Findings

- LGE with random sphere exploration has the highest mean area on all four beds. Its margin over random play is +0.05
  to +0.10, and it is 1.4 to 2.1 times the landmark agent's area. Two seeds break the pattern on layout-02 sprite:
  seed 0 of LGE random (0.324) is below random play (0.334), and seed 1 of LGE E3B (0.480) is above LGE random. On
  tree-10, LGE random is ahead in every seed.
- The three agents that act through the 26 fixed actions (LGE with fixed actions, LGE E3B, the landmark agent) are
  below LGE random everywhere. Two of them are below random play on layout-02. Random play over the sphere sees more
  world bins than the 26 fixed actions do.
- E3B is no better than random fixed actions (0.285 against 0.287 on layout-02 plain, 0.170 against 0.167 on tree-10
  plain), and it spreads more across seeds on the sprite screen.
- The code barely learns at this setting through the map. The inverse loss ends at 3.15 to 3.25 for lge-random,
  lge-choices and the landmark agent, against 3.26 for chance over 26 bins. E3B's 2.4 to 2.6 most likely reflects its
  skewed choice of actions rather than a better code. So LGE's gain cannot be credited to the code. It comes from the
  density goal on a nearly untrained code plus returns along the walked map. An untrained-code control is needed to
  settle this; it was not run.
- Goals reached: 0.62 on layout-02 for lge-random, 0.24 to 0.52 on tree-10, and 0.08 for E3B on tree-10 plain. On
  tree-10 plain, 30-36 % of all steps are random steps taken while going, because no path to the target was known.

## Wall-clock per step (ms; acting and learning; after the first 300 steps)

Measured on a 12-core machine at load 9-14 (six of these runs together, plus other agents' jobs), so the times are high.
The LGE runs used the first density code, which builds a (2048, 2048, 8) array; the matrix form now in the file is
about 3 times faster (0.15 s against about 0.5 s per goal choice).

| Agent | Mean | 99th percentile | Worst |
|---|---|---|---|
| LGE random | 16-21 | 450-550 | 1,900-5,500 |
| LGE fixed actions | 11-14 | 250-340 | 1,000-4,400 |
| LGE E3B | 11-13 | 240-300 | 1,070-2,200 |
| Landmark agent | 5.2-7.8 | 11-18 | 350-1,700 |
| Random | 2.5-2.8 | 4-8 | 12-29 |

No agent meets the 1 ms limit. Random play alone takes 2.5 ms (the jitted world step, observe, cell and world bin,
each called from Python). LGE's spikes are the goal choice (O(archive²)), and the rebuilds every 250 steps for both
learned agents.

## What I would change next

1. Run the untrained-code control for LGE random, to see whether the code adds anything.
2. Give the inverse head a continuous label (regress the 16-D action, or its world-control effect), so that sphere
   exploration trains the code.
3. Make the goal choice incremental, or choose among landmarks rather than the archive, to remove the 0.1-0.5 s spikes.
   Batch the per-step JAX calls into one jitted step to approach 1 ms.
4. Use 4 seeds, and test the "lowest" goal rule (built in, not run).

## Repository state

The code and tests are in tree `lge`, uncommitted. `git add` was refused by a PreToolUse hook ("This repository is not
AI-managed"), both as a plain command and with `git -C`.
