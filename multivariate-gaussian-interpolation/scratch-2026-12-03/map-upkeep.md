# Map upkeep: bounded alternatives to the landmark map's full rebuild (2026-12-03)

Question: can `coverage_learned.Map`'s upkeep cost be bounded per step (APPROACH.md, stage 2, *A budget per step*:
about 1 ms) at the same coverage as the full rebuild every 250 steps?

Code: branch `work/map-upkeep`, `coverage_learned.run(upkeep=..., full_every=...)`, `Map.refresh`, `Map.reassign`;
script `experiments/gcrl-maze/decoder/map_upkeep.py`. Log `map-upkeep.log`.

## What was compared

Landmark agent, cheap setting (width 16, batch 32, one gradient step), sprite screen, full horizon, seeds 0-1 paired
(same starts, same seeds per variant), one CPU process.

- rebuild: the current default; every 250 steps greedy landmarks over the whole play, every transition reassigned,
  new planner.
- refresh (candidate a, never a full rebuild after the first): landmarks, their indices and transitions stay; every
  250 steps the landmarks' codes are made again from their own screens and the radius from the newest 250 steps;
  new steps assigned on arrival (new landmark when far from all).
- window (candidate b): refresh, plus the newest 2,000 screens reassigned to their nearest landmark (their transitions
  moved), window screens far from all becoming landmarks.
- refresh@2000: refresh, with a full rebuild every 2,000 steps.

Map time = encoding for the map, upkeep, assignment and transitions, measured apart from acting and learning; mean
and worst over steps after the first 300 (worst includes one-off compiles of new encode shapes).

## Results

| bed | seed | rebuild area | refresh | window | refresh@2000 | map ms/step mean (rebuild / refresh / window / r@2000) | worst ms (same order) |
|---|---|---|---|---|---|---|---|
| tree-10 sprite (21,492 steps) | 0 | 0.117 | 0.078 | 0.061 | 0.095 | 3.28 / 0.59 / 1.67 / 0.65 | 1816 / 311 / 804 / 744 |
| tree-10 sprite | 1 | 0.114 | 0.089 | 0.043 | 0.095 | 1.88 / 0.47 / 0.67 / 0.64 | 747 / 60 / 125 / 851 |
| layout-02 sprite (7,344 steps) | 0 | 0.170 | 0.142 | 0.132 | 0.193 | 0.78 / 0.41 / 0.58 / 0.41 | 173 / 114 / 132 / 133 |
| layout-02 sprite | 1 | 0.183 | 0.168 | 0.152 | 0.197 | 0.73 / 0.43 / 0.68 / 0.47 | 177 / 6 / 119 / 171 |

Landmarks at the end (rebuild / refresh / window / r@2000): tree-10 462/340/196/332 and 278/227/88/361; layout-02
124/122/79/128 and 149/97/113/149.

## Findings

- No bounded upkeep matches the full rebuild's coverage on tree-10: refresh loses 0.025-0.039 area (−22 to −33 %),
  window loses more (0.06-0.07), refresh@2000 loses 0.019. On layout-02 refresh and window lose 0.015-0.04;
  refresh@2000 gains (+0.023, +0.014), within what two seeds can tell.
- The rebuild's cost grows with the play: 3.3 ms per step mean on tree-10 seed 0 (worst 1.8 s at one step), about
  0.75 ms on layout-02. Refresh holds the map near 0.4-0.6 ms per step mean on both beds, flat in the play length.
- Window is not cheaper than refresh (the 2,000-screen encode and Python reassignment loop) and loses most coverage:
  it ends with the fewest landmarks. Reassigning recent screens without re-making landmarks from them coarsens the
  map. Refuted as a cost-at-equal-coverage remedy.
- Refresh's loss likely comes from never re-making landmarks: landmarks only grow on arrival, and fewer of them are
  kept than a rebuild makes (tree-10 340 vs 462). Its radius reads only the newest 250 steps (not tested apart).
- Most of refresh's remaining per-step map cost is the per-step encode of the screen for `nearest` (a separate jit
  call), which the compiled step of `step_timing.py` would fold into its one function.
- Not yet bounded in the worst case: refresh@2000's full rebuild still stalls 0.7-0.85 s on tree-10. A full rebuild
  spread over steps (greedy landmarks over a growing slice per step, swapped in when done) is the untried candidate
  that could keep the rebuild's coverage at bounded worst-case cost.
- Default left at rebuild (no bounded variant is equal in coverage).
- Not run: infogain-steer with `--memory landmarks` (time box). `map_upkeep.py --infogain` runs it with its
  `Landmarks` replaced by a refreshing one; coverage_infogain would need an upkeep option (and to stop encoding the
  whole play for the map every 250 steps) for the cost side to count there.

# Card 2: the full rebuild spread over steps (branch `work/map-spread`)

Question: does the full rebuild, done a bounded slice per step while the old map acts, keep the rebuild's area with
a map time per step that is bounded and flat in the play length?

Code: `coverage_learned.Spread`, `run(upkeep="spread")`, SPREAD_SLICE = 256 screens of work a step. Every 250 steps
(when no build is under way) a build starts at the current screen `end` and goes through three phases, one slice a
step: encode screens 0..end by the current code (one jitted call of a fixed 256-screen shape), then the radius (median
step of those codes) and the greedy landmarks in time order, then the assignment of screens 0..now (screens after
`end` encoded as they come, far ones becoming landmarks) with their transitions recorded in a new planner. When it
reaches the current screen the map takes the new landmarks, radius and planner; until then the old map acts and
records as before. On the same codes it gives exactly the full rebuild's landmarks and transitions (test). Script
`map_upkeep.py --upkeeps spread`; logs `map-spread.log`.

Same beds and settings as above (cheap code, sprite, full horizon, seeds 0-1 paired; runs are deterministic: the
spread areas repeated exactly across three runs of different speed). Rebuild columns are from card 1.

| bed | seed | rebuild area | spread area | map ms/step mean (rebuild / spread) | p99 (rebuild / spread) | worst (rebuild / spread) |
|---|---|---|---|---|---|---|
| tree-10 sprite | 0 | 0.117 | 0.112 | 3.28 / 1.21 | 0.85 / 6.41 | 1816 / 82 |
| tree-10 sprite | 1 | 0.114 | 0.101 | 1.88 / 1.02 | 0.59 / 5.06 | 747 / 15 |
| layout-02 sprite | 0 | 0.170 | 0.157 | 0.78 / 0.60 | 1.15 / 3.17 | 173 / 11 |
| layout-02 sprite | 1 | 0.183 | 0.182 | 0.73 / 0.62 | 0.53 / 4.67 | 177 / 13 |

Staleness of the swap: a build takes on average 127 steps on tree-10 (worst 249, play 21,492) and 46 on layout-02
(worst 86). At the swap the new landmarks' codes lie a median 0.59-0.67 radii from their screens' current codes on
tree-10 (worst build 1.4-2.1 radii) and 0.30-0.37 on layout-02: the code moves that much while the build runs.

Findings:

- Area: −0.005 and −0.013 on tree-10, −0.013 and −0.001 on layout-02; mean −0.008 (about −6 %), all four below or
  level with the rebuild. Far closer than refresh (card 1, −0.015 to −0.039) or window; close to equal, not shown
  equal by two seeds a bed. Default left at rebuild.
- Cost: the map's mean falls (tree-10 3.3 -> 1.2 ms, 1.9 -> 1.0) and the stall is gone: the worst step goes from
  0.75-1.8 s to 11-15 ms except tree-10 seed 0's 82 ms (a one-off, likely the first call of the 256-screen encode,
  which comes after the 300 steps left out). The p99 rises (5-6 ms on tree-10, 3-5 on layout-02): about half of the
  steps carry a slice.
- Not within the 1 ms budget yet: a slice step costs about 0.5-6 ms in Python and numpy (a synthetic profile of
  ~130 landmarks: 0.4-1 ms mean per slice step on the shared machine), and on tree-10 the mean of the map stays
  about 1 ms per step. A smaller slice lowers the worst step in proportion but lengthens the build (more staleness);
  the work per build grows with the play, so on a long play the slice must grow or the build fall behind.
- Of the per-step map time, the encode of the current screen for `nearest` is its own jitted call each step; a
  compiled step (`step_timing.py`) would fold it in.
- Flat in the play length (tree-10 seed 0, rerun with the map time split by thirds of the play): spread's p99 is
  5.35 ms in the first third and 5.68 ms in the last, worst 58 ms early (the one-off compile) and 9.8 ms late; the
  rebuild's p99 goes 0.58 -> 5.27 ms and its worst 270 ms -> 3.8 s. The rebuild's area repeated exactly (0.117).
