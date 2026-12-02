# The decoder agent's operations per step (2026-12-01/02, branch work/decoder-ops)

Counted by `experiments/gcrl-maze/decoder/decoder_operations.py` (`PLAN.md`, *Measures*: compiled parts by
`cost_analysis()`, numpy map and Python planner by hand; the search is an upper bound, a whole-graph Dijkstra at
every step). Sprite screen (64 floats), 8 bins, one environment. Logs: `decoder_ops_*.log` in this folder.

Prediction before measuring: the gradient steps dominate. Held: 4.02e8 a gradient step, 8.05e8 of 8.08e8 a step.

## Defaults (LATENT 8, WIDTH 256, BATCH 256, TRAIN_PER_STEP 2, REBUILD_EVERY 250), seed 0

| | layout-02 (7,344 steps) | tree-10 (21,492 steps) |
|---|---|---|
| mean a step | 8.08e8 | 8.16e8 |
| largest 100-step mean | 8.18e8 | 8.56e8 |
| worst step (the last rebuild) | 2.15e9 | 5.89e9 |
| acting alone, worst step | 3.2e5 | 7.2e5 |
| gradient steps | 8.05e8 | 8.05e8 |
| rebuild, a step on average / worst | 2.8e6 / 1.35e9 | 1.0e7 / 5.1e9 |
| memory (params, Adam, screens, map) | 4.3 MB | 8.1 MB |
| rebuild's temporary (not in memory) | 51 MB | 258 MB |

Fits (10^9, 256 MB) only. The rebuild's worst step is mostly re-encoding every screen of the play
(n x 1.7e5); the rest is assigning every code to every landmark (n L 25).

## Cheaper settings, layout-02 sprite, full horizon (area by seed; mean count a step)

| setting | area seeds 0-3 (mean) | mean a step | largest 100-step mean |
|---|---|---|---|
| defaults | 0.598, 0.426, 0.434, 0.453 (0.478) | 8.1e8 | 8.2e8 |
| WIDTH 64, BATCH 64 | 0.569, 0.462 (seeds 0-1: 0.516; defaults 0.512) | 2.3e7 | 2.4e7 |
| WIDTH 32, BATCH 64, TRAIN_PER_STEP 1 | 0.605, 0.552, 0.556, 0.421 (0.534) | 4.9e6 | 5.9e6 |
| WIDTH 16, BATCH 32, TRAIN_PER_STEP 1 | 0.535, 0.542, 0.499, 0.650 (0.557) | 1.3e6 | 1.9e6 |
| WIDTH 8, BATCH 16, TRAIN_PER_STEP 1 | 0.584, 0.434, 0.592, 0.598 (0.552) | 5.2e5 | 1.2e6 |

No loss of coverage on layout-02 down to 5e5 a step (1,500 times fewer operations); the cheaper settings are if
anything ahead (0.53-0.56 against 0.48, within about two standard errors of four seeds). The code does get worse:
purity 0.60 at the defaults, 0.52 at WIDTH 16, 0.42 at WIDTH 8; merged 0.01, 0.04, 0.06. On this bed the area does
not follow the code's quality over this range, so the code is not what limits it here. At WIDTH 8 the planner's
search bound (1.5e5) is half the gradient step's count (2.6e5): below this the acting dominates.

Gradient steps a step against width (layout-02 sprite, seeds 0-3, `decoder_ops_t1.log`, `decoder_ops_w16_t2.log`):

| | TRAIN_PER_STEP 2 | TRAIN_PER_STEP 1 | paired difference (1 - 2) |
|---|---|---|---|
| WIDTH 256, BATCH 256 | 0.478 | 0.592, 0.482, 0.481, 0.546 (0.525) | -0.006, +0.056, +0.047, +0.093 |
| WIDTH 16, BATCH 32 | 0.515, 0.368, 0.484, 0.531 (0.475) | 0.557 | +0.020, +0.174, +0.015, +0.119 |

The width does not matter; one gradient step a step beats two in 7 of 8 seed pairs (+0.05 and +0.08). A
hypothesis, not tested: two steps move the code more between rebuilds, so the landmarks placed between rebuilds and
the nearest-landmark lookups drift against codes made at the last rebuild.

No learning at all (TRAIN_PER_STEP 0, the encoder as initialised, `decoder_ops_t0.log`): 0.500, 0.444, 0.558,
0.621 (0.531), with purity 0.20-0.25 and half the screens merged (0.47-0.51), against the trained defaults' 0.478
and random movement's 0.54. On layout-02 sprite the area does not see the code: an agent with a meaningless map
covers as much as random movement and as much as the trained ones. This bed cannot show what computation buys.

## tree-10 sprite, WIDTH 32, BATCH 64, TRAIN_PER_STEP 1

| setting | area seed 0, 1 (mean) | mean a step | largest 100-step mean | worst step |
|---|---|---|---|---|
| defaults | 0.511, 0.306 (0.409) | 8.2e8, 8.1e8 | 8.6e8, 8.5e8 | 5.9e9, 4.8e9 |
| WIDTH 32, BATCH 64, TRAIN_PER_STEP 1 | 0.409, 0.364 (0.387) | 5.9e6, 5.7e6 | 1.05e7, 9.8e6 | 5.8e8, 5.1e8 |

| WIDTH 16, BATCH 32, TRAIN_PER_STEP 1 | 0.442, 0.362 (0.402) | 2.4e6, 2.1e6 | 6.9e6, 5.7e6 | 5.5e8, 4.5e8 |
| WIDTH 8, BATCH 16, TRAIN_PER_STEP 1 | 0.417, 0.325 (0.371) | 1.5e6, 1.2e6 | 5.8e6, 4.2e6 | 5.1e8, 3.7e8 |

At WIDTH 8 seed 0 merges a fifth of its screens (merged 0.21) and the mean is a little below; the planner searched
in 72-75 % of the steps (the merged code with main's choice counts), so its search, bounded at 3e5-4e5, is now as
large as the gradient step (2.6e5).

| untrained (TRAIN_PER_STEP 0), WIDTH 256 | 0.345, 0.192 (0.269); purity 0.15-0.19, merged 0.52-0.74 | | | |

Here the code does count: the untrained encoder is 0.17 and 0.11 below the defaults on the same seeds and below
random movement (0.357, four seeds, earlier log), and every trained setting down to WIDTH 8 (2.6e5 a gradient step)
stays above it. Between the trained settings there is no clear loss (the defaults' seeds differ by 0.2). At WIDTH 16 the gradient step is 1e6 of the 2.1e6-2.4e6 mean:
the rest is the rebuild (assigning every code of the play to every landmark), the search bound and the nearest
landmark, and the 100-step window (6e6-7e6) is set by the last rebuild alone. The 100-step window sits at the 10^7 line: the last rebuilds
(5e8 to 6e8 in one step) add 5e6 to 6e6 to it, and they grow with the length of the play.

## Time on one CPU core (layout-02, 1000 steps, `decoder_ops_time.log`)

Defaults 30-37 ms a step (38-46 ps a counted operation); WIDTH 64/BATCH 64 6-9 ms (280-390 ps); WIDTH 32 4-6 ms
(900-1250 ps). A gradient step alone: 21 ms (52 ps an operation), 2.1 ms (190 ps), 1.9 ms (420 ps). Time does not
follow the count below about 1e7 operations a step: a gradient step has a floor of about 1.8 ms and the play
about 3-4 ms a step of Python, dispatch and the world's step.

## What stops each level

- 10^9: met at the defaults (compute and memory), on both worlds; the rebuild's temporary on tree-10 (258 MB) is
  above 256 MB if working memory were counted.
- 10^8: met with WIDTH 64, BATCH 64 (2.4e7 window) or smaller; memory 3-7 MB.
- 10^7, compute: WIDTH 32, BATCH 64, TRAIN_PER_STEP 1 fits on layout-02 (5.9e6) but not on tree-10 (window
  1.05e7): the late rebuilds (5.7e8 in one step) alone add 5.7e6 to a 100-step window and grow with the play.
  A rebuild spread over the steps between rebuilds, or one that re-encodes only new screens, would hold it.
- 10^7, memory (1 MB): not met at any setting: the stored play (64 float32 a screen: 1.85 MB on layout-02,
  5.4 MB on tree-10) and the planner's try table (LANDMARK_CAPACITY 20,000 x 8 bins x int64 = 1.28 MB, whatever
  the landmarks) each exceed it.

## Follow-up on tree-10 sprite, seeds 0-3 paired (2026-12-02, logs `decoder_ops_tree10_fu_*.log`)

Predictions in `decoder_ops_tree10_followup_predictions.md`. Seeds 0-1 of the defaults and of WIDTH 16 are the
earlier runs (main's merge leaves the defaults' behaviour unchanged); seeds 2-3 of TRIES near + METRIC inverse ran on
the CPU (the GPU was shared), the rest on the GPU.

| setting | seeds 0, 1, 2, 3 | mean | mean ops a step | largest 100-step mean |
|---|---|---|---|---|
| defaults (WIDTH 256, BATCH 256, 2 steps) | 0.511, 0.306, 0.483, 0.452 | 0.438 | 8.1e8 | 8.5e8-8.6e8 |
| defaults, 1 step a step | 0.397, 0.311, 0.409, 0.408 | 0.381 | 4.1e8 | 4.4e8-4.5e8 |
| WIDTH 16, BATCH 32, 1 step | 0.442, 0.362, 0.476, 0.482 | 0.441 | 2.1e6-2.7e6 | 5.7e6-8.3e6 |
| defaults, TRIES near, METRIC inverse | 0.336, 0.266, 0.423, 0.416 | 0.360 | 8.2e8 | 8.7e8-8.8e8 |
| WIDTH 16 ..., TRIES near, METRIC inverse | 0.462, 0.481, 0.316, 0.403 | 0.416 | 2.7e6-3.9e6 | 9.4e6-1.67e7 |

- (a) One gradient step a step against two at the defaults: -0.114, +0.005, -0.074, -0.044 (mean -0.057). The
  layout-02 lead (+0.05) does not hold here: on the bed where the code counts, two steps are better at width 256.
  Predicted +0.02 +- 0.05: wrong in sign.
- (b) WIDTH 16, BATCH 32, 1 step against the defaults: -0.069, +0.056, -0.007, +0.030 (mean +0.003) at 300 times
  fewer operations. Holds. Predicted within +-0.05: held.
- (c) With TRIES near and METRIC inverse: the defaults lose (-0.175, -0.040, -0.060, -0.036; mean -0.078), WIDTH 16
  is mixed (+0.020, +0.119, -0.160, -0.079; mean -0.025), and WIDTH 16 against the defaults is +0.055 (+0.126,
  +0.215, -0.107, -0.013). Predicted both up by 0.05: wrong; the map options do not help on tree-10 sprite here.
  Near tries raise WIDTH 16's 100-step window to 9.4e6-1.67e7, over 10^7 in 3 of 4 seeds (predicted about 1e7).

Budget: the decoder agent runs at the 10^8 level with nothing lost (WIDTH 16, 1 step: 2-3e6 a step, window under
1e7, memory 6.9 MB). The 10^7 level holds in computation for the plain map on this play length only: the window is
the last rebuild (n L), which grows with the play, and near tries push it over. The 1 MB level is not met.
- (d) WIDTH 16, BATCH 32 with 2 steps: 0.447, 0.380, 0.344, 0.453 (0.406; 2.9e6-3.5e6 a step, window 6.5e6-7.9e6);
  1 step minus 2: -0.005, -0.018, +0.132, +0.029 (mean +0.035). Predicted 2 steps ahead by 0.03: wrong. With (a)
  the step count's effect changes sign with width (-0.057 at 256, +0.035 at 16) and its pairs spread by 0.1-0.15:
  no rule on gradient steps a step follows from four seeds.
