# The inverse code under the 16-D action map (2026-12-03)

Question: does the multi-step inverse code of `coverage_learned` learn a useful code when the agent acts in 16
dimensions through `curved-actions`? Two agents saw its loss end at 3.15-3.25 against ln 26 = 3.26 (`lge.md`).
Script `experiments/gcrl-maze/decoder/code_under_map.py` (branch `work/inverse-16d`, commit ca0b837). Logs: `inverse-16d-logs/`.

## What was tested

- Recording: one random play on layout-02, 7,344 steps (its horizon). Each step takes an action uniform on the 16-D
  unit sphere, through the map. Start state of seed 0, the same actions on both screens. Random play visits 140 cells.
  The 8 world bins are taken about equally (852-1,036 each).
  - Screens: plain (the world's observation is the 2-D position itself) and sprite (64 pixels; noise is drawn anew every step).
  - For the noise score, each sprite screen has a twin: the same state with its noise drawn again.
- Codes trained offline on that play the way the agent trains them. `coverage_learned.make_update` with the forward
  head and the same batches: (t, t+k), k uniform on 1..8. The data grows with the play, with TRAIN_PER_STEP steps per
  play step:
  - cheap setting: width 16, batch 32, one step a step, so 7,343 gradient steps;
  - default setting: width 256, batch 256, two steps a step, so 14,686 gradient steps.
- Inverse head labels:
  - choice: the nearest of the 26 fixed unit actions, classified. This is what the agents do now.
  - regressed: the 16-D action itself, through a Gaussian NLL with one learned (scalar) variance, which is a scaled MSE.
    The loss reported is the MSE; chance is 1.0, the mean squared length of a unit action.
  - world: the world bin of the world action, 8 classes. Agents may not use it; it is a reference only.
- References: the untrained encoder (the floor) and the true position (the ceiling).
- Chance for a classifier is the entropy of the labels' shares in the play: 3.233 for the 26 choices, 2.077 for the 8 world bins.
- Scores, with cells along the maze taken from the recording's moves:
  - R² lin: a linear probe from the code to the position, fit on alternate 500-step blocks and scored on the others.
  - R² kNN: the same split, using the mean position of the 10 nearest codes.
  - near: the share of a screen's 10 nearest codes that lie in its own cell or an adjacent one.
  - false: the share that lie more than 2 cells away (`code_bench.false_neighbours`).
  - noise: the median code distance between twin screens, over the median distance between consecutive screens of adjacent cells.
- Training seeds: 0 on plain; 0 and 1 on sprite. The recording is the same for both.

## Scores

Sprite screen, seed 0 / seed 1:

| Code | R² lin | R² kNN | near | false | noise | inverse loss (chance) |
|---|---|---|---|---|---|---|
| position (ceiling) | 1.000 | 0.980 | 0.996 | 0.000 | 0.000 | |
| untrained, cheap | 0.405 / 0.407 | 0.464 / 0.473 | 0.415 / 0.384 | 0.328 / 0.393 | 0.958 / 0.955 | |
| choice, cheap | 0.735 / 0.592 | 0.967 / 0.968 | 0.974 / 0.973 | 0.006 / 0.011 | 0.452 / 0.477 | 3.189 / 3.191 (3.233) |
| **regressed, cheap** | **0.820 / 0.738** | 0.962 / 0.970 | 0.976 / 0.976 | 0.008 / 0.011 | **0.358 / 0.387** | 0.980 / 0.981 (1.000) |
| world, cheap (reference) | 0.789 / 0.870 | 0.933 / 0.959 | 0.975 / 0.978 | 0.009 / 0.004 | 0.393 / 0.436 | 1.928 / 1.940 (2.077) |
| untrained, default | 0.653 / 0.491 | 0.832 / 0.585 | 0.478 / 0.451 | 0.237 / 0.290 | 0.975 / 0.976 | |
| choice, default | 0.643 / 0.507 | 0.873 / 0.815 | 0.960 / 0.964 | 0.012 / 0.008 | 1.054 / 1.084 | 0.692 / 0.739 (3.233) |
| regressed, default | 0.692 / 0.623 | 0.859 / 0.846 | 0.955 / 0.948 | 0.019 / 0.022 | 0.855 / 0.872 | 0.647 / 0.640 (1.000) |
| world, default (reference) | 0.508 / 0.756 | 0.771 / 0.842 | 0.989 / 0.985 | 0.002 / 0.003 | 0.736 / 0.754 | 0.238 / 0.239 (2.077) |

Plain screen, seed 0. The screen is the position itself, so every code is near the ceiling:

| Code | R² lin | R² kNN | near | false | inverse loss (chance) |
|---|---|---|---|---|---|
| position | 1.000 | 0.980 | 0.996 | 0.000 | |
| untrained cheap / default | 0.993 / 0.973 | 0.980 / 0.977 | 0.996 / 0.995 | 0 / 0 | |
| choice cheap / default | 0.997 / 0.917 | 0.980 / 0.868 | 0.996 / 0.996 | 0 / 0 | 3.208 / 3.047 (3.233) |
| regressed cheap / default | 0.991 / 0.986 | 0.978 / 0.978 | 0.996 / 0.995 | 0 / 0 | 0.982 / 0.980 (1.000) |
| world cheap / default | 0.999 / 0.950 | 0.979 / 0.979 | 0.996 / 0.996 | 0 / 0 | 1.932 / 1.794 (2.077) |

## Findings

- The inverse loss near chance does not mean a bad code. On the sprite screen the cheap choice code ends at 3.19
  against chance 3.23. Yet its kNN R² is 0.97, against 0.98 for the true position, and 0.97 of its 10 nearest
  neighbours lie in the same or an adjacent cell (the position itself: 0.996). The untrained code scores 0.47 and 0.40.
  So the code learns the place under the map; what it does not learn well is how far it shuts out the noise. Its noise
  share is 0.45-0.48: two screens of the same state lie half a move apart.
- Regressing the 16-D action helps a little, in the same direction on both seeds:
  - Against the choice classifier at the cheap setting, linear R² rises from 0.74 to 0.82 (seed 0) and from 0.59 to
    0.74 (seed 1), and the noise share falls from 0.45-0.48 to 0.36-0.39.
  - It does as well as the world-bin reference, which agents may not use (noise 0.39-0.44).
  - kNN R², near and false do not change; they are already close to the ceiling.
  - Its regression loss stays near chance (0.98 against 1.0). That is expected: only the about 2 of 16 dimensions that
    reach the world matter, and k up to 8 dilutes how much the first action is determined.
- The default setting (width 256, batch 256, two steps a step) memorises the noisy play rather than coding the place:
  - The training inverse loss falls far below chance, for example 0.69-0.74 for choice against 3.23. Neither the
    choice labels (random sphere actions) nor the world bins can be predicted that well from the place.
  - Every default code carries the noise: noise share 0.74-1.08. A share of 1.05-1.08 for choice means twin screens lie
    as far apart as a move.
  - Its kNN R² (0.77-0.87) is below every cheap code's (0.93-0.97).
  - So a training inverse loss well below chance on a noisy screen signals memorisation, not a good code. At the
    default setting each step of the play is sampled thousands of times (about 2·256·ln 7,344 ≈ 4,500).
- On the plain screen the question is empty: the screen is the position, so every code, the untrained one included,
  is at the ceiling. The 1.6-1.8 loss reported with 8 world bins is reproduced (1.79-1.93).

## Online check

The landmark agent at the cheap setting on layout-02 sprite, seeds 0 and 1: the regressed head against the classifier.
Both were rerun with the same code version.

| Head | Area, seed 0 | Area, seed 1 | Mean | End coverage | Landmarks | Purity | Final inverse loss |
|---|---|---|---|---|---|---|---|
| regressed | 0.151 | 0.187 | 0.169 | 0.235 / 0.253 | 116 / 107 | 0.68 / 0.66 | 0.93 / 0.92 (MSE, chance 1) |
| classifier | 0.170 | 0.183 | 0.177 | 0.249 / 0.275 | 124 / 149 | 0.69 / 0.69 | 3.00 / 3.00 (ln 26 = 3.26) |

- The classifier rerun matches `lge.md` exactly: 0.170 and 0.183.
- The regressed head gives no gain in coverage (0.169 against 0.177; a seed spread of about 0.02-0.04).
- Expected: the landmark agent acts only through the 26 fixed actions, so regressing their vectors carries about the
  same information as naming them. The offline gain came from sphere actions, where nearest-choice labels lose part
  of each action. Regression should matter for agents that act on the whole sphere (LGE random, random exploration),
  not for the tabular landmark agent.
- The landmark agent's low coverage (below random play's 0.328) does not come from a code that fails to learn.
  Offline, the cheap codes put 97 % of nearest neighbours in the same or an adjacent cell. The gap lies elsewhere:
  purity 0.66-0.69, the noise share of about 0.4 (landmarks split by noise), and its 26 fixed actions.

## Next

1. Use the regressed head where the agent acts on the sphere (LGE random). This is the case the offline gain is about.
2. Use a held-out inverse loss (or a noise-share check) to detect memorisation online. At the default setting, a training
   loss below chance is a false sign of a good code.
