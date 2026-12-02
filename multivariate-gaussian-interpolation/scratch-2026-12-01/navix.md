# NAVIX on the coverage problem (work/navix), 2026-12-01

## Predictions, written before running
- Install: navix 4.0.0 (PyPI) leaves jax at 0.12 and the CUDA plugin in place. [checked before the runs: yes, jax 0.12.0.1, CudaDevice(0)]
- Counts on the true state beat random play clearly on FourRooms (far parts: random stays in its start room).
- On DoorKey the door and the room behind it separate the oracle planner from counts: counts reaches the second
  room late or never, the planner within the horizon.
- The rendered screen is large (thousands of values: DoorKey-5x5 at navix's 8-pixel tiles is 40x40x3 = 4800,
  FourRooms 19x19 is 152x152x3 = 69312), so the learned code is slow per step.
- The state explorer sees all parts in about 1.2-2x the number of parts on these deterministic grids (each step reveals
  at least one mechanic until few are left; the last ones need walks).
- (before the long runs) DoorKey-8x8 for 10 tau* = 11030 steps: the oracle planner reaches 0.95 at 3-5 tau*
  (3000-5500 steps), counts later or never (about 0.8), random never.

## Setup
- navix 4.0.0 added to the root project (where the decoder scripts run; gcrl stays free of it). It pins nothing that
  conflicts: jax 0.12.0.1 and jax-cuda13-plugin stay, `jax.devices()` = [CudaDevice(id=0)] after
  `uv sync --all-packages --all-groups`. It pulls in a lot it does not need at run time: flax, rlax, distrax,
  tfp-nightly (a nightly, pinned by the lock), wandb, black, flake8, pylint, tyro.
- Worlds: layout drawn once from seed 0 and kept; reaching the goal restarts at the start in the same step; no time
  limit. Screen: rgb = whole grid at navix's 8-pixel tiles (DoorKey-5x5 4800 values, 6x6 6912, 8x8 12288,
  FourRooms 19x19 69312); symbolic = 75 / 192 values for 5x5 / 8x8.
- Reachable true states / places / parts: DoorKey-5x5 52 / 16 / 132 (the goal sits in the only way into the second
  room, so the rooms behind it are never reached: 4 cells); 6x6 304 / 48 / 388; 8x8 696 / 120 / 964;
  FourRooms 1036 / 1036 / 8288. Object changes in DoorKey: 4 (key picked up, key dropped, door opened, and the
  restart that puts key and door back).
- Logs: navix_doorkey5.log, navix_baselines.log (6x6, 8x8, FourRooms; first version without the places column),
  navix_doorkey_all.log (all agents on DoorKey with places / object changes seen), navix_learned_*.log,
  navix_doorkey8_long.log.
- (before the long learned runs) DoorKey-8x8 rgb, 11030 steps, seed 0: learned (radius 0) ends near random's 0.84;
  learned-moving (purity ~0.6) stays below 0.95 and may not open the door.

## Results (rgb screen, 2 seeds; horizon 3 steps per part unless "long" = 10 tau*)
tau* = the state explorer's steps to every part (both seeds alike: the games are deterministic).

| game | parts | horizon | random | counts | planner (oracle) | explorer | tau* |
|---|---|---|---|---|---|---|---|
| DoorKey-5x5 | 132 | 396 | 0.463 | 0.601 | 0.668 | 0.837 | 159 (0.95 at 152) |
| DoorKey-6x6 | 388 | 1164 | 0.436 | 0.633 | 0.651 | 0.835 | 438 (0.95 at 413) |
| DoorKey-8x8 | 964 | 2892 | 0.368 | 0.458 | 0.493 | 0.829 | 1103 (0.95 at 1024) |
| FourRooms 19x19 | 8288 | 24864 | 0.416 | 0.654 | 0.841 | 0.841 | 8745 (0.95 at 8135) |
(areas; coverage at 0.1/0.25/0.5/1 of the horizon in the logs)

Coverage at the horizon's end: DoorKey-8x8 random 0.53, counts 0.58, planner 0.64; FourRooms random 0.67,
counts 0.92, planner 1.00 (0.95 at 7916 / 7929, all at 8633 / 8635: as fast as the explorer).

Long runs, steps to 0.95 (to all) by the oracle planner: DoorKey-5x5 408 / 435 (449 / 444) = 2.8 tau*;
6x6 2555 / 2563 (2576 / 2587) = 5.9 tau*; 8x8 5920 / 5901 (6002 / 6022) = 5.4 tau*. Counts and random never reach
0.95 in 10 tau* on 6x6 and 8x8 (8x8: counts 0.83, random 0.84 at the end; 6x6 counts 0.83, random 0.82);
on 5x5 random reached it once (725), counts not (0.90).

Wall time per step (2 seeds side by side, GPU shared with other agents): NAVIX step + true-state lookup 2.5-5 ms;
planner and explorer 4-24 ms (their Python searches over up to 1036 states).

## What it says
- Counts beat random clearly on FourRooms (0.654 vs 0.416 area): prediction held.
- DoorKey: the door separates the planner from counts only late: in the horizon all three are close (8x8 0.37 /
  0.46 / 0.49); over 10 tau* only the planner gets all, at 5.4-5.9 tau*. The planner's landmarks are whole true
  states (where the dropped key lies, whether it is held, the door), 696 states x 7 actions of tries for 964 parts:
  the grouping finer than the parts spends tries the score does not count (APPROACH stage 2 item 0). On FourRooms,
  where the true state is the place, the planner is as fast as the state explorer.
- Grouping by the parts instead (place + held + doors, ignoring where a dropped key lies) breaks the planner:
  planner-parts gets stuck (8x8 0.262 from a quarter of the horizon on, 18 places in one seed), since that grouping
  is not a state: a dropped key changes what a step does.
- The gate question of APPROACH item 3 (an explorer that learns the dynamics without knowing F needing most of the
  ten times): the oracle planner is that explorer, and on DoorKey 6x6 / 8x8 it needs 5.4-5.9 tau*. For the owner:
  DoorKey's gate as it stands asks a learner to come within about 2x of an oracle that itself needs over half the
  ten times.
- (before the run) DoorKey-8x8 rgb, 11030 steps: learned-moving-0.01 (one landmark per screen, revisits found)
  comes close to the oracle planner: 0.95 at 6000-7000 steps.

## The decoder agent from NAVIX's picture (seed 0)
- Screen sizes: DoorKey-5x5 4800 values, 6x6 6912, 8x8 12288; FourRooms 69312 (its play buffer for 24864 steps would be
  6.9 GB of float32, over the 5 GB cap: not run; it needs a smaller screen or a uint8 buffer).
- Time per step 13-50 ms (two gradient steps per step plus rebuilds; the shared GPU), against 3-5 ms for the baselines.
- Within the baselines' horizon it does no better than random: DoorKey-5x5 area 0.436 (random 0.463), 6x6 0.473
  (0.436), 8x8 0.321 (0.368); the symbolic screen (75 / 192 values) gives the same numbers.
- Why: most of a grid game's actions leave the screen as it is (pickup, drop, toggle and done where nothing is to
  act on), so the median code step is 0 and so is the landmark radius (`coverage_learned.Map.rebuild`):
  after a rebuild every distinct screen is its own landmark (purity 1.00), and between rebuilds every step makes a new
  landmark: the landmarks' codes are frozen at the rebuild while the code trains two steps per step, so a screen
  seen again lands farther from its landmark than any radius below the drift (2632 new landmarks in 2632 steps on
  8x8, at radius 0 and also at 0.01 of the median moving step = 0.02-0.04, the drift being larger).
- Long run (11030 steps = 10 tau*) on 8x8: learned (radius 0) 0.976 at the end, 0.95 at 9276 (8.4 tau*): its maps
  after rebuilds are exact. learned-moving (radius = the median of the steps that change the code) merges
  neighbours (purity 0.69, 98 landmarks) and never opens the door: 0.400, 48 of 120 places, for all 11030 steps.
  Prediction (learned near random, learned-moving below 0.95) held for learned-moving, not for learned.
- A landmark of one step's radius merges states that differ in what an action does (which way the agent faces
  decides what pickup and toggle do), so the planner cannot carry out key -> door. In a grid game the landmark has to
  be the screen itself.
- learned-moving-0.01 (11030 steps): 0.968 at the end, 0.95 at 9623, 477 landmarks, purity 1.00: the same as radius
  0, since the drift still makes every step between rebuilds a new landmark. Prediction (0.95 at 6000-7000) wrong.
  So between rebuilds the agent acts on fresh landmarks (untried actions at random) and plans only on the map just
  after a rebuild; the gap to the oracle planner (5900 steps) is that. What would close it is a design choice for
  the lead: landmark codes refreshed with the code (re-encoding the landmarks' screens each step, cheap at a few
  hundred landmarks), or matching a screen seen again by the screen itself before the code.
- (before the run) DoorKey-16x16, 50000 steps, explorer and oracle planner: tau* about 1.1-1.2 per part; the planner's
  ratio to tau* grows past 6x6 / 8x8's 5.4-5.9 (more key positions per place), maybe 7-10.

## Live page
- From 00:56 on, coverage_navix.py reports every run (and the walk over the true states) through gcrl.long_runs.LongRun
  (label navix-<game>-<agent>, note: game, parts, agent, screen, seeds, steps, compared to). The module was copied
  from main (21e8454) byte for byte, since this tree could not merge main with uncommitted work.
- DoorKey-16x16: 79128 true states, 5828 parts (walk ~3 min). The first explorer run reached 1.0 before 6337 steps;
  rerun with the explorer no longer searching once all is seen (it was doing a whole walk each step after that).
- DoorKey-16x16 (symbolic screen; the agents here do not read it), 50000 steps, 2 seeds: explorer tau* = 6308
  (0.95 at 5834; 1.08 steps per part, 5 ms per step). Oracle planner: area 0.729, 0.769 from a quarter of the
  run on and never more: it never opens the door (560 of 728 places, 2 of 4 object changes) in 7.9 tau*. Prediction
  (0.95 at 7-10 tau*) wrong: the 79128 true states (mostly where a dropped key lies) x 7 untried actions hold it in
  the first room. Counts and random not run here.

## Exact-screen matching (follow-up card, 01:15)
Rule: between rebuilds a screen seen before goes to the landmark it had (a dictionary of screen hash -> landmark,
refilled at every rebuild from the play's assignment); only a new screen goes by the code; the radius is R times the
median of the steps that change the code. Black box? It assumes only that the same screen means the same place; it
uses no layout, dimension or control meaning. It fails under screen noise (no screen repeats, so it falls back to
the code every step) and under aliasing (two places with one screen are joined; a partial view).
Predictions, DoorKey-8x8 rgb, seed 0, 11030 steps (radius 0: 0.95 at 9276; oracle planner: 5920 / 5901):
- exact, R = 1 (the coordinator's setting): the rebuild still merges neighbours within one step (purity ~0.7), so
  the planner still cannot carry out key -> door: stays near 0.40 like learned-moving, never 0.95. The dictionary
  only fixes revisits, not the merging.
- exact, R = 0.01: one landmark per screen and revisits found between rebuilds: close to the oracle planner,
  0.95 at 6000-7500 steps.
Results (DoorKey-8x8 rgb, seed 0, 11030 steps; navix_learned_exact_doorkey8.log):
- exact, R = 1: area 0.351, 0.383 at the end, never 0.95; 23 landmarks, purity 0.57; 48 of 120 places, door never
  opened. Prediction held: the dictionary fixes revisits but the one-step radius still merges states whose actions
  differ.
- exact, R = 0.01: area 0.748, 0.95 at 6014, all parts at 6094; 696 landmarks = the 696 true states, purity 1.00;
  54.7 ms per step. Oracle planner 5920 / 5901 (all at 6002 / 6022); radius 0 without the dictionary 9276.
  Prediction (6000-7500) held. Coverage at 0.1 / 0.25 / 0.5 of the run: 0.396 / 0.581 / 0.872 (oracle 0.494 /
  0.641 / 0.675, radius 0 0.344 / 0.400 / 0.575).
- (before the run) DoorKey-6x6, exact R = 0.01, 4380 steps: 0.95 near the oracle's 2555-2563.
- DoorKey-6x6 exact R = 0.01, 4380 steps: 0.95 at 2699, all at 2727 (oracle 2555 / 2563); 323 landmarks for 304
  states, purity 1.00; 34 ms per step. Prediction held (5 % slower than the oracle).
What it decides: from NAVIX's picture the decoder agent covers DoorKey as fast as the oracle planner once (a) a
landmark is one screen (radius well under one step: R = 0.01 of the moving-step median) and (b) a screen seen again
finds its landmark between rebuilds. The code itself is not the limit on these games; the gap to tau* is the
oracle's own (grouping finer than the parts). The rule leans on screens repeating exactly, so it does not carry to
the noisy screens of the maze beds; there (b) needs landmark codes kept current instead.
