# Idea cards, session of 2026-11-28/29 (shared by the lead and the partner agent)

Each card: owner, status (idea / building / queued / running / done / refuted), the bed, the change and its flag,
the prediction, the result with run IDs. Edit only your own cards; add new ones at the end with your name as owner.
Findings go to `FINDINGS.md` on the owner's branch; the lead merges branches into main.

## The agent and how to probe it

A *probe* is the present agent (`budget-every-5`'s settings) with `--evaluations 8 --eval-runs 50`, one seed, 4,000
steps on layout-01 or 12,000 where the bed needs it: the session scratchpad's `probe.sh` (train, keeps networks for
`gcrl rescore`) and `sweep.sh` (a sweep over float settings, `--vary SETTING=V1,V2`, one process, no outputs).
Queue it, never start runs by hand:

    cd /home/cboost/Cboost/Experiments/multivariate-gaussian-interpolation
    uv run runs queue add --card CARD --note "NOTE" --dir .worktrees/YOUR-TREE -- \
        /tmp/claude-1000/-home-cboost-Cboost-Experiments-multivariate-gaussian-interpolation/3c9e531c-dc66-46fb-b52c-1b8789274cda/scratchpad/probe.sh PLACE LABEL STEPS [--SETTING VALUE ...] --note "NOTE"
    uv run runs queue list
    uv run runs wait RUN_ID ...          # then: uv run gcrl results LABEL ...

Offline first where the change is on the acting side: `uv run gcrl rescore RUN_ID --variant SETTING=VALUE,...`.

Bases (seed 0): plain layout-01 at 4,000: J^record 0.011, 95 % of F at 1,478. Plain layout-01 asked for areas
(`--goal-map position`) at 12,000: 0.028. Layout-03 at 12,000: 0.196 to 0.244 (run-to-run spread about 0.02).
Noise maze: observation goals 0.064, areas 0.036, 95 % of F at 2,400.

## Cards done tonight (findings 80 to 95)

I1 landing rule (80), area acting through LRTA* (81, 90), I2 momentum learning-limited (83), I3 own actions (84),
I3b held search refuted (94), I4 learned places at landmarks refuted (85), I5 layout-03 rule-limited (82), graph time
taught diverges (91), I5b-d weights refuted (92), I5e exact step 0.149 (93), I5f Fourier step model 0.211 (null),
I6 headwind inward counted tried (86), tries by distance no change (C 0.88 against 0.87), I7 explorer ladder (95):
seeing on the plain maze has 10 to 25 % room left.

## Open cards

- Lead: layout-03's learned time (the step model through which it is taught: 0.149 with the exact step).
- Partner 1: seeing on the noise maze (I4b); the area learner on the maze; new ideas.
- Partner 2: the headwind corridor: the explorer's "ground" rung (work in progress on `work/new-ground`, commit
  "wip(gcrl): the ground rung", stops early on headwind for a reason not found), then the learner's counterpart;
  momentum and delay (findings 74, 83, 84, 94); new ideas.
- Lead lines run tonight: layout-03 with trajectories of 200 steps (seed 0: 0.189; seed 1 and its base queued);
  layout-03 with a Fourier first layer for the time: 0.368, worse.

## Partner's cards

- **I4b-check** (partner, done offline). Do learned places (kept steps within half a full step by the learned time) count
  the right tries on the noise maze? At the stored scale, no: recall 0.02 against position (raw distance 0.03), because
  the scale itself was wrong (I4c). At the right scale the learned time mostly ignores the noise: the same position
  with another noise value is a median 0.13 full steps away, pairs within a quarter step 0.17.
  `partner/places_offline.py`, `partner/noise_floor.py`, `partner/scale_check.py`; noise probe `20261128-222348-probe-noise` at 2,692.
- **I4c** (partner, done: holds; merged into main as 817f902 and e66d07f, the second for LRTA's missed moves and
  bound_by_length). Bug: the graph's scale was measured with each step's travel over the whole observation.
  On the noise maze the noise coordinate made the median travel 6.9 steps (0.87 moved), so the scale was 0.146
  against 1.265 measured on the position (plain: 1.18 to 1.29). Fix: travel on the first `action_dimensions`
  coordinates where `moves_observation` (`graph.travel`), commit 817f902 on `work/partner`. Bed: noise maze,
  layout-01, seed 0, 4,000 steps. Prediction: 95 % of F well under 2,400 (within the check's 1.5 times plain's 1,478,
  i.e. under 2,217), J^record below 0.064. Stop rule: one run; if seeing does not move, the excursions' raw places are
  the limit (I4b next).
  Result (`20261128-230902-noise-scale`, noise, layout-01, seed 0, 4,000 steps, 50 evaluation runs): J^record
  0.064 → 0.015 (plain 0.011: 1.36 times), J 0.125 → 0.043, the person's level reached at 1,811 (before: never);
  seeing unchanged, 95 % of F at 2,400.
- **I4b** (partner, refuted; branch `work/partner` a024d6b, not to merge). Excursions' places by the time-to-goal's embedding (`--places embedded`): a kept step
  is near the place when the Euclidean distance between their embeddings is within half the embedding's length of a
  full step. That length is measured as the graph's scale is: a running median over freshly embedded consecutive kept
  steps, each one's length over its travel on the moved coordinates. The learner keeps its own ring of kept
  observations, actions and embeddings; each step embeds the present observation and re-embeds 16 old ones in turn,
  so every embedding is renewed every N / 16 steps (4,000 kept: 250 steps) at about 6 × 10^6 operations per step,
  plus 400 per kept step for the distances. Raw places before the graph's first build. Offline (`partner/cheap_places.py`):
  the Euclidean measure at half its full step finds the kept steps within half a step of position with recall 0.83
  to 0.94 and precision 0.86 to 0.96 (noise at 1,219 and 2,692; plain); the learned time 0.93 / 0.91 at 34,000
  operations a pair; raw distance on the noise maze 0.03 / 0.30. Bed: noise maze, layout-01, seed 0, 4,000 steps,
  on main with I4c. Prediction: 95 % of F under 1,900 (from 2,400), J^record no worse than 0.02. Second run: the
  plain maze, where it should change little (95 % at 1,478). Stop rule: if noise seeing stays at 2,400, the places are
  not the limit; read where the excursions go.
  Result (layout-01, seed 0, 4,000 steps): noise 95 % of F at 2,469 (base on main with I4c 2,400,
  `20261128-232032-noise-base`), J^record 0.017 (0.015); plain 2,651 against 1,478, J^record 0.013 (0.011):
  `-231957-noise-embedded`, `-232027-plain-embedded`. Refuted, and harmful on the plain maze. The noise maze's
  deficit is set before learning: seeing at 250 is 0.27 against 0.33, and both then gain about 0.65 by 1,811.
- **I4d** (partner, done: holds; branch `work/places-moved`). Early tries and excursions count a place's tries over the coordinates an action moves
  (`graph.moved_coordinates`, the interface's word, as I4c), not the whole observation. Bed: noise maze, seed 0,
  4,000 steps. Prediction: seeing 0.33 at 250 as on the plain maze, 95 % under 1,700. It leans on
  `moves_observation`; without the hint, places stay raw (the no-hints row is a separate difficulty). Stop rule: one
  run.
  Result (`20261128-232802-noise-moved`, noise, layout-01, seed 0, 4,000 steps): seeing is now the plain maze's, evaluation for evaluation
  (0.33 at 250, 95 % of F at 1,478 against 2,400); J^record 0.013 (plain 0.011, 1.18 times), J 0.014 (before 0.042).
- **I8** offline extra: on layout-02 with `--area-graph`, `--graph-untrusted 5` brings J^record from 0.112 to 0.065
  (0.051 / 0.078; positions 0.060 / 0.007); softness 0.1, 32 directions, no LRTA* do not help (0.120 to 0.128).
  `partner/areas2_variants.log`.
- **I8** (partner, building). The area learner acts without routes: asked for an area, the agent searches over the
  learned time to the area directly (`time_to_area`), corrected by LRTA*. Asked for an observation, it uses the graph's
  smooth time, which goes round walls through landmarks. The area time's error is 0.11 at 12,000 steps against the
  time-to-goal's 0.05 (`plain-areas-now`); on layout-02, 0.275 / 0.202 against 0.060 / 0.007 for positions (finding 79).
  Change (`--area-graph`): the time to an area runs through the graph, with the area's own time only on the last
  leg, T(s, A) = softmin(u(A(s)), u(d(s, l)) + D(l, l') + u(A(l'))) over the landmarks (`graph.area_time`).
  Offline first: `gcrl rescore` on `plain-areas-now` (layout-01, 12,000) and `areas-2` (layout-02), seed 0.
  Prediction: layout-01 0.028 → under 0.015; layout-02 0.27 → under 0.10. Stop rule: if rescoring moves neither, the
  area time's last leg is the limit, not the route.
- Partner 3: stage 1's own rows that fail with the present agent (the gate requires them, `PLAN.md` *Stages*): K5,
  a random part in every step (`--variant random-step`): J^record 0.039 against plain's 0.011, seeing fine (1,284);
  K6, the one-way door (`--variant one-way-door`): J^record 0.043, seeing 2,177 against 1,478 (1.47 times). Runs
  `20261128-231917-random-step-now`, `-231918-one-way-door-now` (layout-01, seed 0, 4,000 steps). No acting change
  helps (LRTA* off, 32 directions, `--graph-untrusted 20`: 0.033 to 0.050): learning-limited.

## Partner 2's cards

- **P2-1 ground rung** (partner 2, done; finding 200, merged by the lead as b8275f9). The explorer's ground rung stopped
  on headwind because it got to the corridor's end and could not walk back: aimed walks against the wind's overshoot
  failed and were deleted until its place was cut off. Walks now arrive within a place of a node ahead, failed walks
  are kept as edges walked by their action, nodes within a place are joined, a try that extended closes its direction
  only where taken. Seeing line, 95 % of F, seeds 0/1: headwind 533/555; layout-01 1,176/1,212; layout-02
  1,213/1,456; layout-03 2,205/2,169.
- **P2-2 ground tries** (partner 2, done; finding 201). The ground rule in the learner (`--ground-tries`): early
  tries, excursions and the untried counts count a kept step as a try only if it did not extend the known space
  (moved forward along its action, nothing kept within half a step level with or ahead of where it ended, decided
  when taken). Headwind, seeds 0/1, 12,000 steps: J^record 0.002/0.002 against 0.054, C 1.00 against 0.87, 95 % of
  F at 2,293/2,789. Layout-01, seed 0, 4,000: 95 % at 1,844 against 1,478, level at 2,692 against 820 (cost).
  Runs `ground-tries-headwind`, `-headwind-s1`, `headwind-base-p2`, `ground-tries-01`, `base-01-p2`; layout-03
  (`ground-tries-03`) running.
- **P2-2b ground tries that fell short** (partner 2, queued). Only a step that also ended at least half a step from its
  aim stays uncounted (as the ground explorer counts a direction whose aimed end it knows), so full frontier steps
  in the maze count as before. Commit e82a35a. Bed: layout-01 4,000 (`ground-short-01`) and headwind 12,000
  (`ground-short-headwind`), seed 0. Prediction: layout-01 back to the base (95 % near 1,478, level near 820),
  headwind kept (J^record under 0.01, C 1.00). Stop rule: if layout-01 still pays, read which steps stay uncounted.
  Seed 0, layout-01: 95 % at 1,591 (base 1,478), level 1,811 (base 820), J^record 0.014 (0.011): still pays. In its
  experience 23 % of the first 250 steps stay uncounted (wall slides that fell short), 9 % of 250-1,000.
- **P2-2c closed by a failed second try** (partner 2, done; finding 203: headwind J^record 0.001, C 1.00, 95 % at 1,962;
  layout-01 95 % at 1,416 / 1,268 against 1,478 / 1,239; on `work/new-ground` 895e35b). An uncounted step counts once a step in its sector from
  within half a step of where it ended does not extend (the second push into a wall closes the first); offline on
  the P2-2b layout-01 experience the uncounted share of the first 250 steps falls from 0.23 to 0.03. Code 5cb5beb
  (committed by run `ground-short-01-s1`, which started while it was uncommitted: that run is P2-2c on seed 1, not
  P2-2b). Runs from `.worktrees/p2-runs` from now on. Bed: layout-01 4,000 seeds 0 (`ground-close-01`) and 1
  (`ground-short-01-s1`, base `base-01-p2-s1`), headwind 12,000 seed 0 (`ground-close-headwind`). Prediction:
  layout-01 within the base's spread, headwind J^record under 0.01 and C 1.00. Stop rule: if headwind loses the gain,
  P2-2b is the form to take, with its maze cost.
- **P2-3 settle at an area** (partner 2, done offline; finding 202). Delay 2 + own actions + areas: 32 of 43 runs
  that enter their area leave it; inside, every candidate's next place holds the goal (time 0) and the action acts
  two steps later. The learned time follows the queue (corr 0.79) and the exact step changes nothing (0.090).
  `--settle-steps K` (acting only, commit c342ffc): ties at the least time broken by the time after K more steps of
  the same action. Rescored J: delay 0.172 → 0.119 (2) / 0.110 (4); momentum-areas 0.154 → 0.129; plain areas
  unchanged; J^record unchanged everywhere.

## Partner 3's cards

- **K5** (partner 3, done: a scoring fault, fixed on `work/stage1-rows` e247e77, finding 300). The random step added
  its noise before the maze cuts the action to one step (longer actions carried less of it) and was scored against
  the noiseless best step: the perfect actor scored J^record 0.028 with unit actions (0.0002 at ten times their
  length). Fix: cut to the unit disc before the noise; best step = least expected cost under it. Rescored:
  `random-step-now` J^record 0.009, J 0.009 (before 0.039 / 0.165), plain 0.011: passes (layout-01, seed 0, 4,000
  steps, 50 runs). Scripts `partner3/random_step_floor.py`, `random_step_expected_best.py`, `long_actions.py`.
- **K6-diag** (partner 3, offline, in progress). One-way door, `one-way-door-now`'s networks at 4,000 (layout-01,
  seed 0, 50 runs): true time + true step 0.0001; true time + learned step 0.012; learned time + true step 0.086;
  the plain maze's time (door ignored) + true step 0.036; as trained 0.043. On pairs the door lengthens by more than
  2 steps (4 %), the learned time correlates 0.98 with the plain maze's time, 0.90 with the door's: the time-to-goal
  never learned the door (`partner3/door_floor.py`). Why (`partner3/door_why.py`): the agent pushed into the door
  160 times (stopped on its line) and crossed it rightwards 6 times in 4,000 steps; the step model knows the door
  roughly (from 0.05 right of the line a left step lands 0.18 past it, from 0.2 right 0.02 short); from 0.25 right of
  the line to 0.25 left the learned time is 1.53 (door 15.8, plain 1.0) and its consistency target only 1.77 with the
  true step, under 2, so not counted (`counted_targets`). Nothing in the data raises a wrong-way pair; only the
  push-up and value iteration from below through the step model, which climbs about one step per sweep. J^record is
  flat from 1,811 (0.042) to 4,000 (0.043).
- **K6a** (partner 3, queued, entry 43). Is the door time-limited? `probe.sh 1 door-12k 12000 --variant
  one-way-door`. Prediction: if value iteration is merely slow, J^record falls under 0.02 by 12,000 (plain at
  12,000: 0.009).
  Result (`20261128-233923-door-12k`, layout-01, seed 0, 12,000 steps, 50 runs): J^record 0.041 at 3,970, 0.038 at
  6,902, 0.019 at 12,000 (plain at 12,000: 0.009, 2.1 times); 95 % of F at 2,177. The time itself has not learned
  the door at 12,000 either: plain search with the learned time and step 0.075, door pairs correlate 0.95 with the
  plain time and 0.90 with the door's (`partner3/door_floor_12k.log`); the gain is the graph and LRTA*'s.
- **K6b** (partner 3, done: refuted; `20261128-234353-door-push`, layout-01, seed 0, 4,000 steps: J^record 0.043 / 0.050 / 0.044 at push-up 0.1 / 0.3 / 1.0). Push-up weight on the door: sweep `push_up=0.1,0.3,1.0`, 4,000 steps, seed 0
  (layout-03 showed no effect, finding 92; at the door the push is the only raise). Prediction: 1.0 brings J^record
  under 0.025. Stop rule: no setting under 0.035 -> the push is not the limit.
- **K6c** (partner 3, done: refuted; `20261128-233954-door-consistency`, layout-01, seed 0, 4,000 steps, 50 runs: J^record 0.043 / 0.052 / 0.041 at weights 1 / 3 / 10; 95 % of F by the evaluations at 1,811 / 2,692 / 1,811). Consistency weight on the door: sweep `consistency_weight=1,3,10`, 4,000
  steps. Prediction: 10 under 0.025 if value iteration's speed is the limit. Stop rule as K6b.
- **L2b** (partner, queued). Offline on `poses-2` at the plateau (2,418 steps, 2 seeds): the graph between landmarks is
  right (shortest paths over true times, median 0.96 to 1.10; no edge crosses a wall), and search with the true time
  reaches 0.004. What fails is the smooth T: its direct route u(d(s, g)), with d too short across walls, beats the
  graph's routes. The same networks reach J^record 0.022 with the plain T (`--graph-time nearest --graph-softness 0`,
  which uses d only within the radius) against 0.183; `--graph-untrusted 5` gives 0.105. The base on main
  (`20261128-233135-base-02`) stays at 0.16 from 1,314 to 6,902 and ends at 0.019 (the level only at 12,000).
  Training probes: layout-02 seed 0 at 12,000 and layout-01 seed 0 at 4,000 with the plain T. Prediction: layout-02
  reaches the level by about 2,500; layout-01 no worse than 0.011 and 1,478 (smooth T was chosen before LRTA*, findings
  52 and 59).
- **K6d** (partner 3, done offline: refuted). Graph edges only where experience walked them (an edge l -> l' kept
  where a kept step owned by l reached one owned by l' within K steps), `partner3/door_witnessed.py`: door J^record
  0.0435 as stored -> 0.041 / 0.040 / 0.040 at K 2 / 4 / 8 (`one-way-door-now`, 4,000, 50 runs). The graph is not
  the limit: the direct time and the legs within the radius cross the door themselves.
- **K6e** (partner 3, done: refuted; `20261128-234733-door-consistency-low`: J^record 0.039 / 0.049 at weights 0 / 0.3). The step model smears the door (from 0.05 right of the line a left step is
  predicted 0.18 past it), so the consistency target, 1 + d(m(s, a), g), can hold wrong-way pairs down. Sweep
  `consistency_weight=0,0.3` on the door, 4,000 steps, seed 0. Prediction: if the smeared model holds d down, 0
  lowers J^record below 0.035 (as trained 0.043). Stop rule: neither below 0.038 -> the consistency term is not it.
  L2 results (layout-02, seed 0, 12,000 steps): exact step `20261128-233158-exact-step-02` reaches the level at 6,902,
  J^record 0.006 (base 0.019 at 12,000). Learning rate sweep `-233452-rate-02` (one process): 5e-4 / 1e-3 / 2e-3 give
  0.117 / 0.077 / 0.024 at 6,902 and 0.062 / 0.008 / 0.006 at 12,000 (the base's own setting is 0.062 here against 0.019
  as a run: the spread between runs is large).
- **L2c** (partner, queued). A learning rate of 2e-3 for every part (5e-4 now), the same operations. Bed: layout-01 sweep
  at 4,000 (does it hold where the agent is good?), then layout-02 as a run. Prediction: layout-01 unchanged within
  0.005; layout-02 under 0.05 by 6,902.
- **K6f / K6g** (partner 3, done: K6f no clear effect, K6g refuted). K6f `20261128-235405-door-model-fourier`:
  J^record 0.033, 95 % of F at 1,539 (one of the 4 door runs now reaches; the learned time on door pairs unchanged,
  correlation 0.98 with the plain time). K6g `20261128-235625-door-time-fourier`: 0.318, the time collapses (as on
  layout-03). The door is a barrier of no thickness in one
  direction, which the agent stands on (160 stops on its line in 4,000 steps): the true time jumps by 15 steps
  across it and the step model must cut a step there. Both networks are smooth: the step model smears the door over
  about 0.2 units on both sides (from 0.05 right a left step is predicted at 5.32, past the line; from 0.45 right at
  5.70, short of it), and the learned time from 0.25 right to 0.25 left is 1.5 (truth 15.8); a continuous
  quasimetric goes to 0 as the goal nears the state from any side (finding 70's argument for the Dubins car). A
  Fourier first layer gives either network the frequencies for a sharp edge: K6f `--model-fourier 64`, K6g
  `--time-fourier 64`, 4,000 steps, seed 0. Prediction: if the smear is the limit, one of them brings J^record under
  0.03 (as trained 0.043). Stop rule: neither under 0.038 -> sharpness is not the limit.
- **P2-3b settle within** (partner 2, done; finding 204: areas only. Trained: delay 0.109 → 0.065, momentum 0.127 →
  0.118 (acting only on the base's networks 0.078 and 0.091); kept to goals under a goal map, 442da41 on `work/p2-dev`). Where the candidates' next places lie within half a step of each other
  (a delay, momentum), candidates within `--settle-within` learned steps of the least count as tied, broken by the
  time after `--settle-steps` more held steps; in every search (commits 8210c52, 61de360 on `work/p2-dev`).
  Rescored (settle 4, within 0.5), J^record: delay+own2+areas 0.084 → 0.050, momentum+areas 0.109 → 0.086, plain
  areas 0.028 unchanged (without the spread gate 0.036); observation goals: plain 0.011 unchanged, momentum 0.115 →
  0.126 (worse), delay 0.101 → 0.096. Training probes, seed 0, 12,000: `settle-delay-areas`, `settle-momentum-areas`
  and bases `delay-areas-base-p2`, `momentum-areas-base-p2`. Prediction: as rescored (delay about 0.05, momentum
  about 0.09). Stop rule: if acting in training makes it worse, keep settle to area goals only.
  L2b result: `--graph-untrusted 20` (layout-02, seed 0, 12,000) level at 2,284 against 12,000, J^record 0.006 at the end;
  layout-01 (4,000) level at 820 as before, 0.008. Plain T: level at 3,970 and 1,811. Made the default on
  `work/untrusted-default` (01dd656, finding 104).
  L2c result, layout-01 sweep (`20261128-235309-rate-01`, 4,000): 5e-4 / 1e-3 / 2e-3 give 0.010 / 0.014 / 0.010, no
  change.
- **L2d** (partner, queued). With untrusted 20, what is left on layout-02? (a) rate 5e-4 against 2e-3 (a sweep at 12,000);
  (b) the exact step (truth swap), which tells what the step model still costs. Free moves err 0.20 of a step at
  2,284 and 0.10 at 12,000 (contact moves 0.25 and 0.15; `partner/step_errors.py`).

## Tangents (lead, 2026-11-29 00:10): ideas off the present agent's line

Shared root of the door (K6), layout-02 and layout-03 failures: d is continuous in its inputs, so it cannot jump at a
wall or a one-way door, and the direct term then beats the graph. The tangents attack that root from other sides.

| Card | Idea | Cheapest probe (offline first) | Pass |
|---|---|---|---|
| T3 | Disagreement as distrust: pairs no data constrain (across walls) are where independently trained times disagree; a pessimistic d (max over heads) replaces the untrusted radius generally | layout-02 seed 0 and seed 1 networks: \|d0 - d1\| on wall-crossing pairs vs open pairs at equal true time | ratio > 2 |
| T1 | Spectral coordinates: Laplacian eigenvectors of the walked experience graph (edges only where walked) bend space around walls by construction | stored experience of layout-03 and door: 16 eigenvectors, correlation of embedding distance with true time on wall pairs, against the learned d's | beats the learned d on wall pairs |
| T7 | Landmarks where the time is wrong: place them where steps taken exceed the predicted time, not by coverage | layout-03: where do realized ≫ predicted pairs lie; do they sit at walls | most within a step of a wall |
| T2 | A switching encoder (sign units, straight-through) under the IQE, so d can jump at a line | retrain the time only on the stored door experience; door pair 0.25 right -> 0.25 left (truth 15.8, now 1.5) | above 8 |
| T4 | No learned time: exact shortest paths over hashed cells of walked transitions; the reference for what the neural time buys per bed | rescore with the direct term off and cells as places | reference, no pass |
| T5 | Forward-backward representation (successor measure F·B, Touati & Ollivier): occupancy, not time | card only; about a day to build | - |
| T6 | Distil search + graph into a reactive policy for the 1 ms bound and discrete game controls | card only; not a score gain | - |
- **K6 where it loses** (partner 3, offline, `partner3/door_runs.py`, `door_runs.log`). Of 50 evaluation runs 4 have
  a task the door lengthens by more than 2 steps; they carry 79 % of J^record (0.43 each, none reaches, 22 of 40
  steps on the door's line); the other 46 score 0.0099, the plain maze's level. The row's J^record moves in steps of
  0.009 per door run. From 4,000 to 12,000 steps the learned time on door pairs does not change (learned / plain 1.38
  at both, true 1.31 for the median pair but 15 steps more near the line): the rule has no signal that raises them.
- **K6h** (partner 3, done offline: refuted, `partner3/lrta_reach.py`). LRTA* fills the door's dip half a step at a
  time; a wider `LRTA_REACH` (0.5 / 1 / 2 / 4): door 0.0435 / 0.038 / 0.047 / 0.057, plain 0.0107 / 0.0089 / 0.0121
  / 0.0137 (stored networks at 4,000). Acting radius 1 or 0.5 with walked edges, untrusted 20 or the nearest T: 0.040
  to 0.051 at 4,000, 0.017 to 0.033 at 12,000 (`door_witnessed.log`, `door_radius.log`).
- **K6 base on main with `graph_untrusted` 20** (done, `20261129-000724-door-base-untrusted`): J^record 0.041,
  95 % of F at 2,074. Offline on the stored networks untrusted 20 gave 0.0427 (4,000) and 0.0172 (12,000).
- **K6i** (partner 3, done offline, `partner3/door_capacity.py`, `door_capacity.log`, `plain_capacity.log`). The
  agent's IQE fitted straight to the door's true time (10,000 steps, MSE 0.13) holds the door's cliff to within
  0.25 units of the line (from 0.25 right to a goal 2 left: 15.7 against 16.6; from on the line 11.0 against 17.0):
  the network can hold the door, the rule does not teach it (the agent's 1.5 against 15.8). Plain search over such
  fits is weak on both mazes (door 0.030 / 0.042, plain maze 0.024 / 0.048), so plain search does not single the
  door out.
- **K6j** (done: refuted, `20261129-000742-door-time-fourier-scale`): `--time-fourier 64` at frequency scales
  1 / 2 / 4: J^record 0.038 / 0.202 / 0.293.
- **K6f leak** (done offline, `partner3/door_model_leak.py`, `.log`). The step model leaks through the door and
  walls; the Fourier model halves it. Base at 4,000: door steps error 0.29 steps, 37 % predicted past the line;
  wall steps error 0.30, 57 % predicted beyond the wall by over 0.1 step. `--model-fourier 64`: 0.11 / 28 %, 0.16 /
  34 %. Base at 12,000: 0.25 / 24 %, 0.25 / 50 %. Layout-03 probe queued (entry 81, `model-fourier-03-now`).
- **K6k** (done: refuted, `20261129-001838-door-exact-step`): the door with its exact step (commit c82feb9 gives the door its
  truths). Prediction: if the model's leak keeps the consistency term from lifting door pairs, the learned time
  learns the door (door-pair correlation with the door time above 0.95) and J^record falls under 0.025.
  Result (layout-01, seed 0, 4,000 steps, 50 runs): J^record 0.031 (base 0.041 to 0.043), 95 % of F at 2,179; 3 of
  the 4 door runs still fail. Even through the exact step the learned time from 0.25 right of the line to 0.25 left
  is 1.21 (truth 15.8), its consistency target 1.67. The agent stops on the line 259 times: its own states lie on
  the true time's cliff, within a hair of left-side states whose times are small and held by the data; a continuous
  d is intermediate there (the fit to the truth gives 11.0 from on the line against 17.0), and the consistency term
  for pairs from the line to points within a step left has targets under 2, which do not count
  (`counted_targets`). `partner3/door_exact_step.log`.
  Reading: the door row asks for a time that is discontinuous where the agent stands; a time over the walked
  steps (partner 4's cell graph T4, directed edges only where steps went) is the remedy that fits it.
- **I8** extra, offline with untrusted 20: `--area-graph` gives the plain maze 0.005 (0.009 at weight 1; 0.028 without),
  layout-02 areas 0.048 (0.112), Reeds-Shepp 0.028 (0.024), Dubins 0.025 (0.021; 0.012 without). Untrusted 20 without
  the area graph changes nothing for areas (they do not use the graph's T).
- **L2e** (partner, queued; lead's check of the new default). At 4,000 steps, seed 0: Dubins asked for areas at
  untrusted 20 against 1 (both on main), and noise at 20 against `noise-moved` (0.013). Gate or revert if either loses
  by more than 0.005. Also queued for T3 (partner 4): `base-02-s1`, layout-02 seed 1 at main's settings, 12,000.
- **L2f** (partner, building). Layout-02's seeing stalls at 0.39 from step 435 to 756 in every run (base, untrusted 20,
  plain T, exact step). In `untrusted20-02` the agent stands in a corner at (4, 2) from step ~450 to ~750 and pushes east
  into the wall, its commanded goal (2, 2) four steps west (`partner/stall_02.py`). The trajectory's clock cuts every 50 steps,
  but the planner commands the same landmark again (still the least tried, as it is never reached), and LRTA*'s
  corrections are wiped at every renewal. Two changes, as flags: (a) `--failed-goals`: a trajectory that ends by
  its clock without arriving counts one try in every sector of its goal landmark, so an unreached goal yields to the
  others (R-max's "known" for a place the agent cannot get to now); (b) `--keep-corrections`: LRTA*'s memory is
  kept when the renewed goal is the same. Bed: layout-02 seed 0 at 12,000, layout-01 at 4,000. Prediction: (a) removes the
  stall (seeing 0.5 or more at 756, 95 % under 2,000); (b) alone does less (untrusted 20's T differences outgrow a raise
  of one step a step). Stop rule: one run each.
- **P2-4 K24 dead actions** (partner 2, done; finding 205: J^record 0.007 against 0.008, 95 % at 1,478 as the base; passes). The continuous head and search widened to actions
  of n dimensions: planar directions padded with zeros, plus a quarter as many fixed random unit directions over all
  n; early tries, untried probes and the consistency targets padded; LRTA's memory sized by the action; moved
  coordinates at most the observation's. The agent does not learn which dimensions are dead. Commit c816463 on
  `work/p2-dev`; 9.6 × 10^8 operations per step. Bed: layout-01, seed 0, 4,000 (`dead-actions-01`), base
  `base-01-p2-u20` on the same code. Prediction: within the check's 1.5 times the base (J^record, 95 % of F).
  Stop rule: one run; if it fails, read whether search picks actions that waste length on dead dimensions.
- **L2g** (partner, built: `work/model-on-action` cc221f5). The step model learns a step's departure from the action
  (`--model-on-action`: output added to the action on the moved coordinates, where `moves_observation`), so a free step
  needs nothing learned. Free moves err 0.20 of a step at 2,284 on layout-02 (`partner/step_errors.py`), and the
  exact step moved the level from 12,000 to 6,902 there (untrusted 1). Bed: layout-02 seed 0 at 12,000, layout-01 at
  4,000. Queue once `exact-u20-02` shows the step model still costs. Prediction: free-move error under 0.05 by 1,000;
  layout-02 J^record at 1,314 under 0.03.
  L2d results (layout-02, seed 0, 12,000, untrusted 20): exact step `20261129-000515-exact-u20-02` level at 2,284 as
  without (J^record 0.006 against 0.017 at 2,284, 0.005 against 0.006 at the end): the step model now costs little.
  Rate sweep `rate-u20-02`: 5e-4 / 2e-3 give 0.048 / 0.257 at 1,314, 0.010 / 0.079 at 2,284, 0.008 / 0.006 at the
  end: a faster rate is worse early. L2c/L2d refuted.
  L2e results (seed 0, 4,000): Dubins areas at untrusted 20 J^record 0.062 against 0.133 at 1 (`20261129-000841-dubins-areas-u20`,
  `-001008-dubins-areas-u1`); noise 0.007 against 0.013 (`-001045-noise-u20`). The default holds.
- **P2-5 momentum: step or time?** (partner 2, done; finding 206: the time. Trained with the exact step 0.205 against 0.127). Momentum + areas on the present code is 0.127 against the plain
  maze's 0.028 with areas (finding 83's 1.24 times was against an older, weaker plain base). Momentum now keeps a
  true step (46be205). Acting with it changes nothing (0.125; with settle 0.076 against 0.091): acting is not the
  limit. Probe: trained with `--exact-step` (truth swap), layout-01, seed 0, 12,000 (`momentum-areas-exact-step`),
  base `momentum-areas-base-p2`. Prediction: if the step model's teaching is the limit (as layout-03's 0.149), well
  under 0.1; else the time's own learning is. Stop rule: one run.
  L2f results (layout-02 seed 0, 12,000; layout-01 4,000): refuted. `failed-02`, `keep-02` and the base `base-fg-02`
  stall alike (0.39 seen from 435 to 756), all end at 0.005 to 0.006; `failed-01` as the base. Not the mechanism:
  the stuck agent is not on an excursion (its place's tries are 175 east and 1 in three other sectors, so early tries
  would leave) but searching, and LRTA* never raises the place. In the stored networks at 435 the smooth T is at most a
  full step for 83 % of pairs 3 or more true steps apart (hard minimum 32 %), and below 0 for 34 % of all pairs. The
  soft minimum over 257 routes lies 0.5 to 1.5 full steps below the hard minimum, and the untrained time is
  compressed, so LRTA* spares every place "within a step of the goal" and search chooses among near-equal times. By
  756 this is gone (0 %). An early-phase hazard of one seed here; `partner/softmin_bias.py`. Not pursued further.

### Tangents: status (partner 4)

- **T3 — done, fails; not built** (finding 500). Layout-02 ratio 2.64 at true 10-20 (one seed wrong, the other right);
  layout-03 2.0 / 2.1 / 1.48 with a gap of 1-2 steps against 9-step under-estimates: both seeds learn the same
  straight line. Scripts `tangents/t3_*`.
- **T1 — done; passes by rank on layout-03, fails on the door** (finding 501). Spectral 0.94 vs learned -0.02 on
  walled pairs, but a distorted metric (0.65 relative error on open pairs); the walked-cell shortest path is near exact
  (0.02-0.04), so T4 goes first. Scripts `tangents/t1_*`.
- **T7 — done, refuted** (finding 502): the places where d rose on over-long walks sit at walls and corners no more
  than all visited places do. Script `tangents/t7_excess.py`.
- **T4 — done; parked as a rescore variant** (finding 503, `--graph-cells 0.5`): routes through walked cells take
  layout-03 0.224 → 0.028 (s1 0.148 → 0.038), door 0.019 → 0.010, layout-02 0.006 → 0.009, but layout-01 0.008 → 0.019
  (cycling at the goal: the cell time's slope is coarse). Fails the lead's rule on layout-01 only. Scripts `tangents/t4_*`.
- **T8a/T8b — check 1 done, refuted; check 2 not run** (finding 504): the IQE holds layout-03's true time (MSE 0.155);
  cones fit worse, attention 256 fits 0.096 at 0.8 the ops; keys do not gather at walls. Script `tangents/t8_fit.py`.
- **T9 / T9b — done, refuted** (finding 505): a blocking head (t f + (1 - t) g) and a ray-marched occupancy are no
  better than measured-Fourier at walls; the trunk's smoothness limits sharpness. Scripts `tangents/t9_*`, `t9b_*`.
  L5 training v1 (`20261129-020207-cleanup-03`, failed goals on, as mset-03): 0.135 against 0.147; an oracle prune on
  its own networks still gives 0.112. Replay (`partner/cleanup_replay.py`): passages counted step by step while the
  learned time is compressed made every pair look fast, and landmarks moving at builds lost the counts; by 3,000 steps 0
  to 48 of about 200 wormholes cut. v3 (`work/edge-cleanup`): passages counted anew from the whole ring store at every
  build, near = within a full step on the moved coordinates: 270 of 323 cut by 3,000, 104 of about 3,300 true edges.
  No-loss v1 (4,000): layout-01 0.004 (mset-01 0.004), layout-02 0.008 (0.007). v3 queued with same-code bases
  (entries 238-243).
  S6 sweep (`20261129-023313-short-tries-01`): J at 820 / 1,219 / 1,811: share 0 0.048 / 0.050 / 0.018, 0.1 0.043 /
  0.033 / 0.015, 0.25 0.020 / 0.015 / 0.006; J^record at the end 0.004 / 0.004 / 0.005; seeing at 820 0.84 / 0.84 /
  0.81. Probes queued (244 to 249): layout-01 seeds 0 and 1 and layout-02, 0.25 against main bases.
  Layout-03 seed 1 on main without failed goals (`20261129-023635-mdefault-03-s1-main`): 0.109, 95 % at 1,912, no
  stall (with the narrow form 0.187). Narrow failed goals: not a default. Findings 308 and 309 merged into main
  (7803892, effbf10 pending).
- **P2-20 result** (finding 227): 4 seeds batched: momentum + areas 0.093 (0.079-0.108), plain + areas 0.014
  (0.011-0.020): K17 about 6.6 times; settle: J 0.148 → 0.105 in every seed, J^record unchanged.
- **P2-21 result** (finding 228): x2 keeps none of layout-03's gain (0.162 against 0.125 at x4); layout-02 x1 / x2 /
  x4: 0.009 / 0.007 / 0.013. Chosen: x4 for every part of quasimetric-model (p2-dev e8301f3).
- **P2-22 every part at 2e-3** (partner 2, queued, entries 250-259): pairs on the same code (p2-runs f470048), new
  against main's rates (--learning-rate 0.0005 --time-learning-rate 0.002): layout-01 and 02 at 4,000, layout-03
  seeds 0 and 1 batched at 12,000, the door at 12,000, Dubins areas at 4,000.
  S6 probes (`--short-tries 0.25` vs main bases; J at 820 / 1,219, J^record end, 95 % of F): layout-01 s0 0.020 /
  0.016, 0.004, 1,306 vs 0.054 / 0.043, 0.005, 1,311; s1 0.064 / 0.040, 0.004, 1,704 vs 0.053 / 0.041, 0.004, 1,119
  (seeing 1.52 times); layout-02 0.005 / 1,807 vs 0.013 / 1,887. Not a default.
- **S6b** (partner 3, queued, entries 260 to 262; 7d674c0 `--short-excursions`). The same only for excursions'
  tries after the first graph build; early tries keep full steps. Layout-01 seeds 0 and 1, layout-02. Prediction:
  seed 0's early J gain kept, seeing within 1.2 times on seed 1.
- **Step model width** (partner 3, offline, `model_width.log`). The gated Fourier step model at 128 x 128 errs 0.096 /
  0.075 (probe-03 / door-12k data, 2,350 gradient steps), at 64 x 64 0.113 / 0.094, against 0.081 / 0.064 at 400 x
  300 and 0.248 / 0.150 for the plain 400 x 300: a fifth of the operations per call for a little accuracy, if the
  budget is wanted for more gradient steps of the time (finding 217). Not run.
  S6b results (`--short-excursions 0.25`): layout-01 s0 J 0.051 / 0.036 at 820 / 1,219 (base 0.054 / 0.043), 95 % at
  1,499 vs 1,311; s1 1,051 vs 1,119, J end 0.004 vs 0.011; layout-02 0.009 / 2,547 vs 0.013 / 1,887 (1.35 times).
  Refuted as a default; the short-action line ends here (finding 309 stands).
- **T10 — done, refuted** (finding 506): a walk guard on the consistency targets refuses 70 % of leaks but 46 % of right
  moves (lenient: 11 % / 5 %); the replay's far ratio 0.34 → 0.56 is target inflation. Scripts `tangents/t10_*`.
- **T11 — done** (to go into a finding with T4 if revisited): the true time read at half-step cell centres costs
  layout-01 J^record 0.002 → 0.010 (quarter-step 0.005): T4's layout-01 loss is the cells' granularity; interpolating
  between confirmed neighbour cells is the remedy to try. Script `tangents/t11_piecewise.py`.
- **T13 — done, refuted** (finding 508): depth 2 is worse than depth 1 with learned (0.091 → 0.107) and fitted (0.071 → 0.078) towers, at 5x the ops. T11b (interpolated cell time) also refuted (finding 507).
- **P2-22 result** (finding 229): every part at 2e-3 wins layout-03 (0.141 / 0.136 against 0.166 / 0.224), ties
  layouts 01, 02 and the door (earlier levels), loses Dubins + areas over 4 seeds (0.145 against 0.111). Fallback
  queued: the step model at 5e-4, the rest at 2e-3, on Dubins 4 seeds and layout-03 2 seeds (entries 265, 266).
- **D** (partner 3, from the lead, gate-critical). Layout-03 seed 1 sees 95 % of F only at 10,017 / 11,974 in
  partner 2's batched runs (`rate-all-03`, `rate-old-03`, member 1). Diagnosis (`partner3/stall_rate_old.log`): the
  goal-behind-a-wall trap of finding 304 again: the untried planner re-commands landmark (10, 10) for 2,702 of 2,932
  steps (3,970-6,902), true time 40 to 47, learned 2 to 3, graph 1.3 to 3. Queued (267 to 270): batched seeds 0 and 1
  vs seed 1 alone on one code (is it chaos?), and failed goals with patience 4 (940dc87, `--failed-goal-patience`) on
  layout-03 seeds 0 and 1 batched and on the door at 12,000. Prediction: seed 1 sees 95 % before 5,300 (the gate's 3
  times the explorer), the door stays under 0.012.
- **P2-22 fallback result** (finding 230): with the step model back at 5e-4 layout-03 is exactly main's: its gain is
  the step model's rate; on Dubins the area time's rate alone gives 0.131 (main 0.111, all 0.145). Decided with the
  lead: only the time-to-goal at 2e-3, in quasimetric-model's method (d6c3f3c, merged); the step model's rate is a
  trade-off for the owner.

### Partner 2's summary (03:30)

Findings 200 to 230; branches merged into main by the lead through d6c3f3c (work/new-ground, work/p2-dev).
- Headwind (K7): the ground explorer rung fixed (200); seeing lines after the seeing fix: ground rung headwind 522 /
  552, layout-01 1,172 / 1,200, layout-02 1,210 / 1,456, layout-03 2,205 / 2,169 (210). Ground tries in the learner
  take headwind from J^record 0.054 to 0.001, C 0.87 to 1.00, 95 % of F at 993 after the fix (201, 203, 210);
  layout-03 mixed over two seeds (208, 218): opt-in `--ground-tries`.
- Seeing bug (210): states touching a wall above or right of their cell counted outside F; `cell_holding` fixes it;
  learners' 95 % of F moves a lot (layout-01 1,478 → 1,311), explorers' little; re-read old runs with `gcrl results`.
- Layout-03 (with the lead): the step model in the consistency targets keeps the far time short (214); the
  measured-Fourier model recovers most of it in replay (216) but the run needs more gradient steps (217); the
  time-to-goal at 2e-3 is now the present agent's (220, 228): layout-03 0.086 / 0.112 against 0.147 / 0.130 (failed
  goals on), the door 0.004 against 0.030, layout-02 slightly worse (225); cheaper consistency does not beat the
  rate (221); the min bias of the targets is not layout-03's limit (213); every part at 2e-3 helps layout-03 through
  the step model but costs the Dubins car (229, 230): an owner's trade-off.
- Delay (K18): settle on goal-map goals (204): J halves; on the current defaults 0.053 / 0.059 against plain + areas
  0.024 (224): about 2.2 to 2.5 times; own actions cost plain + areas (219).
- Momentum (K17): fails, about 6.6 times plain + areas over four batched seeds (227); half the learning rule (far
  area time short; min bias, 209, 211; `--area-double` lifts the far band, 212), half acting (209); the step model is
  not the limit (206); no acting change helps; single-seed J^record gains did not hold (223); settle's J gain holds
  in all four seeds.
- K23 no hints: the missing straight-at-the-goal action (207): `--landing-action`, opt-in, part of the gain.
- K24 dead actions: n-dimensional actions (205): passes.
- Lesson: K17-like beds need batched seeds and a same-code denominator; single runs across code changes misled twice.
Open: nothing queued. Scripts: notes `scratch-2026-11-29/p2/`.
  D results (finding 310): seed 1 alone `20261129-030702-single-03-s1-again` 0.109 / 1,912; batched with seed 0
  `-030402-batched-03-s01` 0.224 / 11,974 (= partner 2's run): chaotic per seed. Patience 4 batched
  (`-030710-patience4-03-s01`): seed 1 0.131 / 4,262, seed 0 0.192 vs 0.166; door 12,000 0.005. Parked.
- **(a)** (partner 3, finding 311; 9d82160 `--model-hidden`). Step model 128 x 128 with a gradient step every 4
  (8.9e8 ops per step). Batched layout-03 (`20261129-031116-model128-every4-03-s01`): 0.098 / 0.156 against 0.166 /
  0.224. Checks queued (281 to 292): layout-03 s0 and s1 alone 12,000, layouts 01 and 02 4,000, the door 12,000,
  Dubins areas 4,000, each with a same-code base. Prediction: layout-03 lower on both seeds, others within 0.005 and
  1.2 times on seeing.
  (a): merged into main by the lead (fd342bc). Partner 2's finding 231: one run per side on layout-03 resolves only
  about 0.08 (sd 0.05 per run); seeds 2 and 3 batched added for both sides (entries 294, 296).
- **P2-23/24 results** (finding 232): K7 passes with ground tries on two seeds (0.002 / 0.003, C 1.00, 95 % at 1,198 /
  885); K18 about 4-5 times (0.058 / 0.076; settle J 0.077, J^record 0.055).
- **P2-25 ground tries as a default** (partner 2, queued, entries 293-302): 3 seeds batched per side on main's code:
  layout-03 12,000, layouts 01 and 02 4,000, Dubins areas 4,000. Pass: no loss beyond the resolvable gap (finding 231);
  then the default on p2-dev.
  L5 v3 results (seed 0, same-code bases): layout-03 12,000 `cleanup3-03` 0.107 against `base3-03` 0.125; layouts 01 and
  02 at 4,000: 0.005 / 0.005 and 0.013 / 0.013. Finding 111.
- **L6** (partner, queued). Joined legs (`--joined-legs`, `work/edge-cleanup` bd823b1): the smooth T's legs go only to
  landmarks the graph joins (paths within the radius) to the landmark nearest each end by position; the direct route
  only where those two are joined. Harness (one-edge joining over the stream-cut graph): mset-03 0.147 → 0.018,
  time-lr4-03 0.086 → 0.031, base3-03 0.125 → 0.050, cleanup3-03 0.107 → 0.132 (its cut alone 0.135); mset-01 / 02 no
  loss. As implemented, rescored: cleanup3-03 0.111, base3-03 0.121 (no gain: base3-03's paths still hold the
  wormholes). Training probes queued: `joined-cleanup-03` (both), `joined-03` (legs only), layout-03 seed 0, 12,000.
  (a) single-seed checks, same code (J^record / 95 % of F): layout-03 s0 0.115 / 1,121 vs 0.125 / 1,177; s1 0.195 /
  never (C 0.82, the wall trap) vs 0.109 / 1,912; layout-01 0.004 / 1,311 vs 0.005 / 1,311; layout-02 0.012 / 1,536
  vs 0.013 / 1,887; door 12,000 0.005 vs 0.005. Layout-03 is decided by which seed falls into the trap. Four seeds per
  side queued: (a) and base seeds 2 + 3 batched (294, 296); patience 4 on seeds 0, 1 alone and 2 + 3 (305 to 307).
  (a) four seeds on layout-03, 12,000 (J^record / 95 % of F; seeds 0, 1 alone, 2, 3 batched): (a) 0.115 / 1,121,
  0.195 / never (trap), 0.127 / 1,288, 0.122 / 3,622 (mean 0.140); base 0.125 / 1,177, 0.109 / 1,912, 0.108 /
  1,288, 0.143 / 4,286 (mean 0.121). Dubins areas 0.078 vs 0.049. Refuted (finding 311's batched gain was chaos).
- **D-cells** (queued): layout-03 seeds 0-3 batched with --graph-cells 0.5 in training; count trapped runs (diagnostic, over budget).
- **D-patience** (partner 3, done: not a default). Patience 4 on layout-03, seeds 0, 1 alone, 2 + 3 batched:
  J^record 0.160, 0.134, 0.103, 0.132 (mean 0.132) vs base 0.125, 0.109, 0.108, 0.143 (0.121); 95 % at 1,177, 2,432,
  1,288, 5,621 vs 1,177, 1,912, 1,288, 4,286. Trapped runs (`trap_census.py`: goals within 0.75 of one point for
  at least 0.3 of steps 1,000 to 12,000): base 1 of 6 readings (batched seed 1, 0.77), patience 0 of 6, (a) 1 of 4.
  D-cells first try (310) failed: runs with `--graph-cells` died at the first evaluation (stored calls asked the cells
  as a network); fixed c829ae1 (test first), requeued as entry 311. Finding 312 written (59508f0).
  The walked experience knows the trap (`partner3/walked_travel.py`, `.log`): in batched seed 1 at 3,970 and 6,902
  steps the trapped goal is 48 and 53 cell hops away over the walked cells (true 40 to 47 steps), learned 2 to 3.
- **P2-25 result** (finding 233): ground tries as a default cost layout-03's seeing (median 1,843 against 1,288 over
  three seeds, around three times the grid explorer); layouts 01, 02 and Dubins equal; J^record within noise. Not a
  default; K7 passes with them as an option (an owner's trade).
- Findings 231 to 233 added since the 03:30 summary: layout-03 needs ~0.08 gaps at 3 seeds (231); K7 passes with
  ground tries, K18 about 4-5 times on main's code (232); ground tries not a default (233).

### Partner 2: for the report (04:10)

Now default (main):
- The present agent's time-to-goal learns at 2e-3, four times its other parts (`quasimetric-model`'s
  `time_learning_rate`; Config's own default 0 follows `learning_rate`, so the quasimetric baseline is unchanged).
  Evidence (220, 225, 228): layout-03 0.086 / 0.112 against 0.147 / 0.130 (seeds 0, 1; failed goals on), the door
  0.004 against 0.030, layout-01 as before, layout-02 slightly worse (0.011 / 0.008 against 0.007 / 0.006); twice
  the rate keeps none of layout-03's gain.
- Seeing counts a state touching a wall above or right of its cell in the free cell it touches (`cell_holding`,
  210): a scoring bug fix; learners' 95 % of F moved a lot (layout-01 1,478 → 1,311), explorers' little.
- The explorer's ground rung (200) as the seeing line where the grid explorer cannot push on: headwind 522 / 552,
  layouts 01-03 1,172-2,205.
- Actions of any number of dimensions (205): K24 dead actions passes (0.007 against 0.008).
Opt-in, with evidence (an owner's trade where marked):
- `--ground-tries` (201, 203, 232, 233): K7 headwind passes with it (J^record 0.002 / 0.003 against 0.026 / 0.018,
  C 1.00 against 0.87, 95 % of F at 1,198 / 885); costs layout-03's seeing (median 1,843 against 1,288 over 3
  seeds). Trade: K7 against layout-03's seeing.
- `--settle-steps 4 --settle-within 0.5` (204, 227, 232): on goal-map goals only; J halves on the delay (0.147 →
  0.077) and drops on momentum (0.148 → 0.105 in all four seeds); J^record unchanged. Harmless on the plain maze.
- `--area-double` (212): lifts the far area time to the truth under momentum; J^record not robust (seed 1 none).
- `--landing-action` (207): without hints, J 0.078 → 0.053 (the hint itself 0.023); gated to worlds with no
  straight action.
- `--consistency-part` (221): cheaper consistency; does not beat the rate. Tool only.
- Every part at 2e-3 (229, 230): layout-03 gains through the step model's rate (0.141 / 0.136 against 0.166 /
  0.224), the Dubins car loses (0.145 against 0.111 over 4 seeds). Trade: layout-03 against the car.
Rows (later difficulties) on main's code:
- K7 headwind: passes only with ground tries (above).
- K17 momentum: fails, about 6.6 times plain + areas over 4 seeds (227); half the learning rule (far area time
  short, a min bias, 209, 211), half acting; the step model not the limit (206); no acting change helps; remedies
  together do not add (223).
- K18 delay (own actions + areas): about 4-5 times by J^record (232); settle halves J.
- K23 no hints: J^record passes earlier; J gap is the missing straight action (207).
- K24 dead actions: passes (205).
Refuted or negative:
- The double estimate for layout-03's time-to-goal (halves or two encoders, 213): the min bias is not layout-03's
  limit there; targets under 2 and `consistency_near` change nothing in replay (214).
- Cheaper consistency to buy gradient steps (221); the learning rate x8 (217); the Fourier step model on momentum's
  far time (209); every learned time x4 on momentum (222/223); own actions free on the plain maze (219: they cost).
Method lessons:
- Layout-03 (and momentum) single runs differ by rounding as much as by seed: J^record ± 0.05 per run, 3 seeds
  resolve ~0.08 (231); seeds on both sides of every change, batched where cheap.
- Replaying the time-to-goal's own training on stored experience (notes `p2/replay_near_03.py`) answers "which
  part of the rule" questions in minutes: the step model in the targets (214, 216) and the gradient-step count (217).
  L6 results so far. Harness trapped runs (never within a step, never 5 true steps nearer): base3-03 9 → 0 with joined
  legs, mset-03 7 → 0, seed-1 run 6 → 0. Training v3 (cut counted in the collector, path joining), layout-03 12,000:
  joined + cleanup 0.127 / 0.192 / 0.089 (seeds 0-2, mean 0.136) against base 0.125 / 0.224 / 0.108 (0.152); joined only
  (seed 0) 0.106. Harness on v3's own seed-0 networks: 0.031 against its stored graph's 0.127: the in-training cut was the
  gap (collector counts lag a build and are lost where landmarks move). v4 (6a061ba): the build counts passages between
  its new landmarks from the stores. Queued: `joined-cleanup4-03` (seeds 0-2), `base4-03` (same code), and 01/02 at 4,000.
  **D-cells result** (`20261129-040126-cells-03-s0123`, layout-03 seeds 0 to 3 batched, 12,000, `--graph-cells 0.5`
  in training): J^record 0.019 / 0.016 / 0.016 / 0.023, J 0.032 / 0.038 / 0.055 / 0.031, 95 % of F at 1,118 / 2,023 /
  1,288 / 2,871, the person's level by 12,000 for seeds 0 to 2; trapped 0 of 4; 1.19e9 operations per step (acting
  5.0e8): 19 % over the reference level.

### Partner 3: summary of the night (as of 05:10; updated at 09:40 below)

What I would tell the owner. Findings 300 to 313 (on `work/stage1-rows`; merged into main up to 312, 313 pending).

**Defaults that came from this work (in main)**
- The random step's scoring (finding 300, e247e77): the action is cut to the unit disc before the noise and the best
  step is the least expected cost under it, as `PROBLEM_STATEMENT.md` defines it. Before, a longer action carried
  less noise and a perfect actor scored J^record 0.028. Row K5 passes: 0.009 against the plain maze's 0.011.
  Random-step records before it were scored the old way. Rewriting `tests/canaries.json` waits for the owner.
- The measured Fourier step model (findings 302, 305 and 307, 9adaed9). The Fourier frequencies are in cycles per
  measured step of each coordinate. The features sit beside the observation, times a gain learned from 0. The most
  accurate step model offline on every bed: car 0.037 against 0.046, hints withheld 0.056 against 0.092, door 0.104
  against 0.200, layout-03 0.114 against 0.259, headwind 0.014 against 0.044. On the same code it passes the checks:
  hints withheld, random step, layouts 01 and 02, noise (95 % of F at 1,311, the plain maze's), television, and the
  door at 12,000 (0.005 against 0.010). Dubins with areas sits at the rule's edge: 0.070 / 0.069 against 0.062 /
  0.068. The Fourier map over declared bounds (the first form) collapsed the Dubins car (0.454) and slowed seeing
  where bounds are withheld. It changes the quasimetric-model canary's numbers.
- The door's truths (c82feb9): `--exact-step` and error measures now work on the one-way door.

**Opt-ins with evidence, off by default**
- `--failed-goals` (partner 1's) with `--failed-goal-sectors least` (finding 308) or `--failed-goal-patience N`
  (finding 311). They free a trapped layout-03 seed but cost elsewhere; with every sector they cost the door
  (0.030 against 0.005, finding 307). Not defaults.
- `--short-tries` / `--short-excursions` (finding 309). The step model never sees actions shorter than a step,
  which explains the present agent's early J on layout-01 (with the exact step J is 0.016 instead of 0.060).
  Cutting a quarter of the early tries short fixes it on seed 0 but slows seeing on seed 1 (1.52 times). Mixed.
- `--model-hidden` (a smaller step model, finding 311/312), `--model-learning-rate`, `--consistency-near`: no
  gain.

**Key readings**
- Layout-03's seeing is chaotic per seed (finding 310): one seed alone reaches 95 % at 1,912; batched with
  another, at 11,974. When it is late it is the goal-behind-a-wall trap: the untried planner re-commands one
  landmark, true time 40 to 47, learned 2 to 4. The trap holds a run for at least 0.15 of its steps in 6 of about
  30 stored runs. The gate needs several seeds on layout-03, and single-seed differences there are noise unless
  large (partner 2's finding 231).
- Acting over walked cells (`--graph-cells`, partner 4's) in training removes the trap and takes layout-03 to 0.016
  to 0.023 on four seeds (finding 313). It costs 1.19e9 operations per step and loses layouts 01 and 02 (0.020 to
  0.027). Both the gain and the cost are in acting. An acting rule that uses cells only where they disagree with
  the learned time is the open card, now partner 4's.

**Refuted** (each in a finding): on the door, the push-up, the consistency weight, a Fourier time-to-goal, walked
graph edges, a wider LRTA* reach and near targets (301, 306). Gaussian attention as the step model (303). A step
model weighted at walls or with a loss power above 2 (S3, S5). The nearest-kept-step correction (S1). A cheaper
step model with more gradient steps (312). Patience as a default (312).

**Open**
- An acting rule over cells within the budget (partner 4).
- The Dubins car's +0.005 with the measured Fourier model.
- The young Fourier model's early J on layout-01.
- The cells' overflow on the car's 6 coordinates.
- Still running: door at 12,000 with cells (320, 321) and the Dubins areas base (323); the Dubins run with cells
  (322) crashed on the overflow.
- **P2-26 K18's split** (findings 234, 235): the towers fitted to the exact delayed time halve the gap to plain
  (0.039 / 0.043 against 0.058 / 0.076; plain 0.014); against whole steps the delay's area time is like the plain
  maze's except on the ~1 % of states the queue carries into the area (2.5-2.8 times); the area-time replay
  (notes `p2/replay_area.py`): a subset of tried actions does not make the near band long, the rate x4 brings the far
  band to the truth. Momentum bed not run (GPU memory); partner 4's T15 covers it.

### Gate readiness on layouts 01-03 (preview, not the gate) — partner 2, 04:40

Layouts 01-03 only (04-12 are the gate's own, untouched). Runs: (a) main's present defaults: `base-01-s012`,
`base-02-s012` (seeds 0-2, 4,000 steps), `base4-03` (seeds 0-2 batched, 12,000); (b) + partner 1's joined legs and
edge cleanup: `joined-cleanup4-01`, `-02` (seed 0 only, 4,000), `joined-cleanup4-03` (seeds 0-2, 12,000). Explorer
lines re-read after the seeing fix (210), mean of seeds 0 and 1: grid 460 / 460 / 609, places 1,091 / 1,286 / 1,841.
Script: notes `p2/gate_preview.py`.

| set | layout | seeds | first eval with J^record <= 0.021 | J^record at the end | 95 % of F (grid ratio) |
|---|---|---|---|---|---|
| a | 01 | 0,1,2 | 1,219 / 1,811 / 1,811 | 0.004 / 0.004 / 0.005 | 1,311 / 1,119 / 1,013 (2.85 / 2.43 / 2.20) |
| a | 02 | 0,1,2 | 2,692 / 820 / 4,000 | 0.010 / 0.007 / 0.014 | 1,730 / 2,002 / 2,504 (3.76 / 4.35 / 5.44) |
| a | 03 | 0,1,2 | never / never / never | 0.166 / 0.224 / 0.108 | 1,177 / 11,974 / 1,288 (1.93 / 19.7 / 2.11) |
| b | 01 | 0 | 1,811 | 0.005 | 1,311 (2.85) |
| b | 02 | 0 | 1,811 | 0.011 | 1,359 (2.95) |
| b | 03 | 0,1,2 | 3,970 / 12,000 / never | 0.020 / 0.020 / 0.038 | 1,177 / 3,089 / 1,288 (1.93 / 5.07 / 2.11) |

The gate's two numbers as PLAN computes them (medians and means over layouts and seeds; a 4,000-step run held at its
last evaluation; the mean over layouts of each layout's mean over seeds, on the 12,000-step evaluation grid):
- Seeing, median grid ratio: (a) 2.85 over 9 runs (≤ 3: passes narrowly); (b) 2.85 over 5 runs. Places-rung ratio:
  (a) 1.20, (b) 1.06. The median sits on layout-01 and 02 runs (2.4-3.0), which are steady; layout-03's tail (19.7,
  5.07) moves it little.
- Reaching, the first evaluation where the mean J^record over layouts ≤ 0.021, against ~8,300: (a) never (0.064 at
  6,902 and 8,300, 0.060 at 12,000; layout-03 alone is 0.17 mean); (b) at 6,902 (0.018; 0.028 at 3,970).
Readability (finding 231): layout-03's J^record varies ± 0.05 per run, so (a)'s "never" is solid (its mean 0.166 is
three standard deviations of a 3-run mean above 0.021), while (b)'s 6,902 rests on layout-03 runs at 0.020 / 0.020
/ 0.038 right at the level: one more seed, or a rounding redraw, can move the crossing by an evaluation either way
(3,970 to 12,000); and (b)'s layouts 01 and 02 rest on one seed each (their spread is small: ±0.003 in (a)).
- **LM** (partner 3, from the lead: learned moved coordinates; offline done, `partner3/learned_moved*.py`, `.log`).
  u = o V with V from the linear inverse model a ~ dO V over the stored steps (least squares, rcond 1e-3). Inverse
  R^2 / u against the true position (R^2 of a linear map): hints withheld 0.905 / 1.000, noise maze 0.879 / 1.000,
  16-coordinate embedding 0.882 / 1.000, tanh embeddings 0.90 / 1.000, layout-03 plain 0.66 to 0.85, Dubins car
  -0.22 / 0.41 (fails: the action's effect depends on the heading). The forward fit dO = W a gates badly (noise maze
  0.008). Joined legs told the place by u, rescored: partner 1's joined-cleanup4-03 0.020 / 0.020 / 0.038, learned
  = hinted; the embedding, where legs are off today, 0.006 vs 0.010 as trained (true projection 0.006); hints
  withheld 0.022 vs 0.017. Next: the build (projection fitted at graph builds, gated at R^2 0.5).
- Cells cost at 12,000 on the door (3 seeds batched): 0.011 / 0.010 / 0.009 vs 0.005 / 0.004 / 0.005.
- LM written up as finding 314 (eda12ca on `work/stage1-rows`); the build was not started (09:00 line). Plan: the
  moved coordinates as a projection fitted by the inverse model over the stores at each graph build, gated at R^2
  0.5, about 30 call sites, hinted path bit-identical; first users joined legs and edge cleanup; then train hints
  withheld and the embedding, 2 to 3 seeds batched, against same-code bases. `work/p3-lm` holds only the merge of
  main and `work/edge-cleanup`.
- Dubins areas with the measured Fourier model, seeds 2 to 4 batched (`20261129-042355-mfourier-dubins-areas-s234`):
  0.080 / 0.070 / 0.049; Fourier-off base for them requeued (342).

### Partner 3: update at 09:40 (after the 04:31 crash)

- Findings 313 (cells in training: gain and cost both in acting) and 314 (learned moved coordinates, offline, with
  the build plan; not built) are on `work/stage1-rows` (eda12ca). 313 is merged; 314 waits.
- Row checks for partner 1's candidate `--edge-cleanup --joined-legs` (6a061ba), layout-01 seeds 0 and 1 batched,
  4,000 steps, same-code bases (J^record / 95 % of F):
  - television 0.005 / 0.006 and 1,311 / 1,527, against the same: pass;
  - random step 0.003 / 0.002 and 1,133 / 1,344, against 0.002 / 0.001 and 1,133 / 1,344: pass. J reaches the
    person's level at 1,811 against 820.
- The Dubins car with areas, the measured Fourier model against the Fourier layer off, five seeds: 0.070, 0.069,
  0.080, 0.070, 0.049 against 0.062, 0.068, 0.064, 0.054, 0.066. Means 0.068 against 0.063 (+0.005), seeing
  level. A steady cost at the rule's edge.
- The cells cost on the door at 12,000 (3 seeds): 0.011 / 0.010 / 0.009 against 0.005 / 0.004 / 0.005.
- Open, unchanged: an in-budget acting rule over cells (partner 4); the learned-coordinates build (finding 314's
  plan); the young Fourier model's early J on layout-01 (finding 309).
- Branches: `work/stage1-rows` eda12ca (finding 314) to merge. `work/p3-lm` holds only the merge of main and
  `work/edge-cleanup` and can be removed. `work/p3-build` is merged.
- Queued at 09:50: layout-01 early J, measured Fourier against Fourier off, seeds 1 to 3 batched, 4,000 steps (344,
  345); partner 1's candidate on momentum + areas and on delay 2 + own actions 2 + areas, seeds 0 and 1 batched,
  12,000 steps, each against a same-code base (346 to 349, from `work/p3-build` 5e95258).
  L6 v4 results (same-code bases): layout-03 12,000 seeds 0-2 `joined-cleanup4-03` 0.020 / 0.020 / 0.038 against
  `base4-03` 0.166 / 0.224 / 0.108; door 12,000 0.004 / 0.006 against 0.005 / 0.004; noise 4,000 0.006 ×3 against
  0.007 / 0.008 / 0.007; headwind 12,000 0.013 / 0.017 against 0.026 / 0.018; layouts 01 / 02 at 4,000 0.005 / 0.011
  against 0.005 / 0.013. 9.80e8 operations per step. Early guard (end without a landmark within a full step keeps its
  legs): layout-01 at 820 0.028 (no guard 0.035, plain 0.022), layout-03 0.025 / 0.026 (0.020 / 0.020): not taken
  (finding 113). Defaults on `work/edge-defaults` (7dc3b32).

## Partner's summary for the report (2026-11-29, 11:30)

What changed the agent (all merged or ready to merge; findings 100 to 113):
- **The graph's scale on the moved coordinates** (I4c, 100; fix): on the noise maze the scale was 8.7 times too small.
  Noise maze J^record 0.064 → 0.015. Also LRTA*'s missed moves and bound_by_length (e66d07f).
- **Places over the moved coordinates** (I4d, 103): the noise maze sees as the plain maze (95 % of F at 1,478 against
  2,400), J^record 0.013.
- **Untrusted weight 20** (L2b, 104; now default): the smooth T's direct route across walls beat the graph's routes.
  Layout-02 reaches the person's level at 2,284 against 12,000.
- **Areas through the graph** (I8 / I8b, 102 / 105; opt-in): layout-02 asked for areas 0.179 → 0.006, as observation
  goals; the Dubins car is worse with it (0.012 → 0.059), so it stays off by default.
- **Edge cleanup + joined legs** (L4-L6, 110 to 113; ready as defaults on `work/edge-defaults`): layout-03's remaining
  shortfall was two learned-time errors hiding each other, edges across walls and legs across walls (oracle: true legs
  + no wall edges 0.006). Cutting edges the agent's own stream contradicts, counted in each build from the stores, and
  keeping the legs to landmarks the graph joins to each end's nearest: layout-03 mean J^record 0.166 → 0.026 over 3
  seeds at 12,000 steps, within the reference level (9.80e8 operations per step), no loss on layouts 01 / 02, the door,
  the noise maze or headwind. Both need the environment's word that actions move the first coordinates; elsewhere off.

Refuted or null (kept as findings): learned places for excursions (101), crowded tries (107: faster on layout-02 only),
learning rate / model on action / failed goals + kept corrections on layout-02 (106; kept corrections cost layout-02,
108; failed goals alone free layout-03 seed 1's trap, partner 3), raising places not left (109).

Open:
- Joined legs cost a little early on layout-01 and the noise maze (the person's level at 1,811 against 820); a guard
  exists as a patch, not taken.
- The early compressed learned time (finding 106, 109) makes LRTA* spare every place within a step of the goal; stalls of
  100 to 330 steps are common early; no clean remedy yet.
- Edge cleanup and joined legs lean on `moves_observation`; without the hint they do nothing (the no-hints and embedded
  rows keep the old graph).
- Seeing on layout-02 is near the places explorer (crowded tries 1,164 to 1,697 against 1,192 to 1,404) only with a
  setting that slows layout-03.

### Partner 2: final report (09:45; replaces the 04:10 section and merges the gate preview)

Findings 200 to 235 (all merged into main). Branches: work/new-ground, work/p2-dev merged; nothing unmerged.

**Now default (main)**
- The present agent's time-to-goal learns at 2e-3, four times its other parts (`quasimetric-model`'s
  `time_learning_rate`; Config's default 0 follows `learning_rate`, so the quasimetric baseline is unchanged; a test
  pins both). Evidence (217, 220, 225, 228): layout-03 0.086 / 0.112 against 0.147 / 0.130 (failed goals on), the door
  0.004 against 0.030, layout-01 unchanged, layout-02 a little worse (0.011 / 0.008 against 0.007 / 0.006); twice the
  rate keeps none of layout-03's gain. The reason (214, 216, 217): with a sharp step model the far time climbs with
  gradient steps, and the run has only ~2,350.
- Seeing fix (210): a state touching a wall above or right of its cell counts in the free cell it touches.
- The explorer's ground rung (200): the seeing line where pushing on is needed (headwind 522 / 552 steps).
- Actions of any number of dimensions (205): K24 passes.

**Opt-in, with evidence; owner's trades marked**
- `--ground-tries` (201, 203, 232, 233). Trade: K7 headwind passes with it (two seeds: J^record 0.002 / 0.003 against
  0.026 / 0.018, C 1.00 against 0.87, 95 % of F at 1,198 / 885) against layout-03's seeing (median 1,843 against
  1,288 over three seeds); layouts 01, 02 and the cars unchanged.
- `--settle-steps 4 --settle-within 0.5` (204, 227, 232): goal-map goals only; halves J on the delay, lowers it on
  momentum in all four seeds (0.148 → 0.105); J^record unchanged.
- Every part at 2e-3 (229, 230). Trade: layout-03 gains through the step model's rate (0.141 / 0.136 against 0.166
  / 0.224) against the Dubins car (0.145 against 0.111 over four seeds).
- `--area-double` (212), `--landing-action` (207), `--consistency-part` (221): partial or tool-only.

**Rows (later difficulties) on main's code**
- K7 headwind: passes only with ground tries (above).
- K17 momentum: fails, ~6.6 times plain + areas over four batched seeds (227). Half the learned area time, half
  acting on the older base (209); on main's defaults partner 4 finds the far area time no longer short; no acting
  change helps (227); single-seed J^record gains did not hold (223).
- K18 delay (own actions + areas): ~4-5 times by J^record (232). The towers fitted to the exact time halve the gap
  (234); against whole steps the learned area time is like the plain maze's except on the ~1 % of states the queue
  carries into the area (235). Rest is acting.
- K23 no hints: J^record passes; J's gap is the missing straight action (207).
- K24 dead actions: passes (205).

**Gate readiness on layouts 01-03 (preview, not the gate; layouts 04-12 untouched)**
(a) main's defaults: `base-01-s012`, `base-02-s012` (seeds 0-2, 4,000 steps, held at their end), `base4-03` (seeds 0-2,
12,000). (b) + partner 1's edge cleanup and joined legs at work/edge-cleanup 6a061ba: layouts 01 and 02 seeds 0-2
at 12,000 (`joined-cleanup4-0x-to-12000`, `joined-cleanup-0x-s12`), layout-03 seeds 0-5 (`joined-cleanup4-03`,
`joined-cleanup-03-s345`). Explorer lines (re-read, 210): grid 460 / 460 / 609, places 1,091 / 1,286 / 1,841.

| set | layout | seeds | J^record at 8,300 (held) | 95 % of F (grid ratio) |
|---|---|---|---|---|
| a | 01 | 0-2 | 0.004 / 0.004 / 0.005 | 1,311 / 1,119 / 1,013 (2.85 / 2.43 / 2.20) |
| a | 02 | 0-2 | 0.010 / 0.007 / 0.014 | 1,730 / 2,002 / 2,504 (3.76 / 4.35 / 5.44) |
| a | 03 | 0-2 | 0.166 / 0.224 / 0.108 (never ≤ 0.021) | 1,177 / 11,974 / 1,288 (1.93 / 19.7 / 2.11) |
| b | 01 | 0-2 | 0.004 / 0.004 / 0.004 | 1,311 / 1,119 / 1,013 (2.85 / 2.43 / 2.20) |
| b | 02 | 0-2 | 0.007 / 0.006 / 0.008 | 1,359 / 2,483 / 2,313 (2.95 / 5.40 / 5.03) |
| b | 03 | 0-5 | 0.021 / 0.046 / 0.045 / 0.182 / 0.048 / 0.065 | 1,177 / 3,089 / 1,288 / 9,251 / 1,025 / 1,058 (1.93 / 5.07 / 2.11 / 15.2 / 1.68 / 1.74) |

The gate's two numbers as PLAN computes them:
- Seeing, median grid ratio over layouts and seeds: (a) 2.85 over 9 runs; (b) 2.64 over 12 runs: both ≤ 3, on
  layout-01 runs; layout-02's ratios are 3-5.4 in both sets.
- Reaching, the first evaluation where the mean J^record over layouts ≤ 0.021 (against ~8,300): (a) never (0.064 at
  8,300, 0.060 at 12,000); (b) at 12,000 (0.016), not by 8,300 (0.026: layout-03's mean 0.068 over six seeds, one seed
  at 0.18). With seeds 0-2 alone (b) crossed at 6,902: seeds 3-5 moved it to 12,000, as finding 231 warned.
Readability: (a)'s "never" is solid; (b)'s crossing rests on layout-03, whose per-run spread (± 0.05, one 0.18
outlier) moves it by evaluations; layouts 01 and 02 are steady (± 0.003).

**Refuted / negative**: the double estimate for layout-03's time-to-goal (213); targets under 2 and consistency_near
(214); cheaper consistency to buy steps (221); the rate x8 (217); a subset of tried actions as the cause of a long
near area time (235); own actions free on the plain maze (219).

**Method lessons**: layout-03 and momentum runs differ by rounding as much as by seed (± 0.05 per run; 3 seeds
resolve ~0.08; seeds on both sides of every change, batched where cheap) (231); replaying a learned part's own
training on stored experience (`p2/replay_near_03.py`, `p2/replay_area.py`) answers "which term of the rule"
questions in minutes (214, 216, 217, 235); exact truths are cheap where the dynamics allow (the delay's forced
queue, 234) and value iteration where not (momentum, 209).

**Running at 09:45**: nothing of mine. Trees: `.worktrees/new-ground`, `p2-dev`, `p2-runs`, `p2-main`, `p2-gate`,
`p2-mset` (all clean; p2-gate fixed at 6a061ba). Scripts: notes `scratch-2026-11-29/p2/`.

### Partner 2: final report, addendum (11:15; the n-D and overfitting work after 09:45)

Findings 236 to 240. 236 to 238 and 240 are merged; 239's last line (ed61a72 on work/p2-dev) is not.

**n dimensions** (owner's focus)
- 237: a fixed set of search candidates does not scale with the action's dimensions; refining around the best
  (`search_rounds`) does in principle. On learned times the refinement hurts (it finds the model's errors), and costs
  1.04 / 1.48 / 1.91e9 operations per step at R = 0 / 2 / 4. It stays off.
- 238 / 239: the n-D search candidates, the consistency actions and the straight action over every moved coordinate
  (3a459e4, merged; bit-identical in 2-D) lower J^record on box3 (0.282 / 0.311 against 0.322 / 0.332) and on box4
  (0.289 / 0.301 against 0.417 / 0.413), on top of partner 1's n-D sectors. Seeing is unchanged by them. Box4's seeing
  stalls at C 0.12: there are 2n² direction classes (32 in 4-D), so tries per class thin out. This is a scaling limit
  for the report.
- Dubins check of `search_rounds=2`: at 6 GB the rescore was OOM-killed twice. It now runs in batches of 5
  (`p2/rescore_mapped.py`, log `p2/dubins_rounds.log`) and was **still running at 11:15**. Nothing has been recorded
  from it yet.

**Overfitting to the maze: the curved observation** (`embedded-curved`, finding 240)
- Learned places (`--places learned`) are not the remedy. On layout-01 seeds 0-1: C 0.46 / 0.58 against 0.28 / 0.80,
  J^record 0.169 / 0.055 against 0.225 / 0.015. Before the first graph it changes nothing (C 0.18 / 0.32 at 250).
- The rules that count nearness in units of the declared step all break when a step moves 0.06-0.27 against 0.5:
  - local_tries (early tries and excursions)
  - graph.travel (the scale)
  - edge cleanup's passages
  - LRTA*'s missed-move test
  - ground tries' extended / closed
- Not affected:
  - newness and the untried planner (both in learned time)
  - seen sectors and the straight action (off there)
  - the explorer's radii (in the world)
- Partner 3's `--local-scale` (0db6ecd) mends layout-01 (C 1.00 by 2,692, J^record 0.006 / 0.006).
- **Merge-ready, opt-in, not probed**: work/p2-local 71208d6, on 0db6ecd.
  - Under `--local-scale`, edge cleanup's passages count nearness within the step measured near each landmark, and
    also run where actions do not move the observation (before, the `moved` gate kept them off under every
    embedding).
  - LRTA* counts a move missed against a quarter of the step its model predicts at the place (`predicted_step`).
  - Tests: `test_local_scale_rules.py` (3; two slow); the fast set passes.
- Still to run (the wind-down stopped it): embedded-curved layout-03, seed 0, 12,000 steps, with `--local-scale`
  plus 71208d6, against partner 3's `20261129-110343-local-scale-curved-03-s0` (J^record 0.086, C 1.00).

**Trees**: `.worktrees/p2-dev` (findings), `p2-local` (71208d6), `p2-curved` (6738600, the places-learned probe),
`p2-box2`, `p2-box3` (box4 pair). All are clean.

### Tangents: summary (partner 4, 2026-11-29, final at 11:20)

Root attacked: the learned time is continuous, so it cannot jump at a wall or a one-way door. Findings 500-515.

- **Built and kept (opt-in):**
  - Walked cells as the graph time (`--graph-cells 0.5`, findings 503, 509). Cells are joined only by stored steps, and
    a route's learned legs go only to near cells that walking confirms. Layout-03 0.224 → 0.028 on stored networks;
    partner 3's 4 seeds trained with them 0.016-0.023 against 0.108-0.143. In budget once the cells keep their
    embeddings from the build and are searched with the build's encoder (8.4e8 operations per step; mixing encoders
    breaks it). The cars are refused (no moved coordinate).
  - The margin rule (`--graph-cells-margin 3`, 511, 512, 514): the graph's time, raised to the cells' less 3 steps
    where they disagree.
    - Rescored on joined legs + cleanup: layout-03 0.026 → 0.014 with no cost on 01/02.
    - Trained 3 seeds on layout-03: 0.026 → 0.019, but 1.07e9 operations per step (7 % over budget).
    - The lead keeps grid cells maze-only.
  - Cells without a grid (`--graph-cells-landmarks`, 513, rescore only): the landmarks are the cells, and an edge
    exists only where the stream stepped between them. Layout-03 0.026 (grid 0.024-0.028), no hints.
    - box3-nd: landmark cells 0.201 against 0.210 as acted (even); grid cells 0.299 (the grid form fails in 3-D).
    - The Dubins car and box3 with little seen fail for other reasons (pose time, seeing).
- **Refuted:**
  - disagreement of two seeds as distrust (500)
  - spectral coordinates as a time (501)
  - landmarks where walks overrun (502)
  - cones and attention as the time; the IQE holds the true time (504)
  - blocking and ray-marched step models (505)
  - a walk guard on consistency targets (506)
  - an interpolated cell time (507)
  - two-step search under momentum (508)
  - the step model as momentum's lever; its far time is right on main, too long within 6 steps of the area (510)
- **Unfinished:**
  - K17's acting diagnostic (515; `tangents/t19_momentum_acting.py` is ready, about 40 min in one slot)
  - a learner that builds landmark cells
  - an area form of the cell time (goals under a map, momentum + areas)
  - an in-budget margin rule that skips the graph's legs where the cells agree
- **Lessons:**
  - The walked experience itself (Dijkstra over walked cells) is near exact where the learned time fails (501). What
    remains is giving the search a usable slope from it near the goal (507).
  - Offline jobs must share memory deliberately: this morning several capped jobs together crashed the laptop, and
    two-member rescores exceed 6 GB as trained. Use `offline.sh`, one member per process.

### Partner's summary, additions after 09:15
- Edge cleanup + joined legs made defaults (finding 113): door, noise and headwind without loss.
- The early hazard is the graph's unmeasured scale (finding 114); measuring it on observed travel helps acting early
  but not training (115). The cleaned graph's age between builds is the largest remaining gap on layout-03's slow
  seeds (115); building twice as often is just over the budget.
- n-D direction classes (116): in three dimensions the agent now explores the whole box (95 % of F by 8,519 to
  10,736 steps against 7 to 14 % seen); reaching there is still far from the level (0.26).
- `embedded-noisy` (partner 3, from the owner; on `work/p3-lm` in 582f0fb, taken up by a run's commit):
  tanh(A [x, v] + b), with v 4-D Gaussian noise (deviation 0.5 on the observation scaled to [-1, 1]) drawn anew each
  step. Every feature mixes position and noise; goals are embedded with v = 0; scoring stays the world's. Queued:
  layout-01 seeds 0 and 1, 4,000 steps (386). Plain requeued as 385, curved runs as 387 and 388 after GPU
  out-of-memory failures.
  `embedded-curved` on layout-01, 4,000 steps (`20261129-103804-curved-obs-01-s01`): J^record 0.225 / 0.015, J
  0.312 / 0.086, C 0.28 / 0.80. Seeing breaks on one seed and slows on the other.
  Layout-03 at 12,000 steps, seeds 0 and 1 batched: curved observation + curved actions
  (`20261129-104150-curved-both-03-s01`) J^record 0.397 / 0.388, C 0.11 / 0.16; plain (`-104600-plain-03-s01-p3lm`)
  0.020 / 0.020, 95 % of F at 1,177 / 3,089. Curved observation alone on layout-03 requeued single-seed (391) after a
  GPU out-of-memory failure.
  Linear `embedded`, layout-01, 4,000 steps (`20261129-104707-embedded-01-s01`): J^record 0.005 / 0.006, J 0.081 /
  0.088, 95 % of F at 1,314 / 1,490. The plain base was requeued single-seed (396, 397) after GPU out-of-memory.
  Why the curved observation breaks seeing: a full step is 0.5 observation units in the linear embedding (median;
  10-90 % 0.31-0.50) and 0.145 / 0.181 in the curved one (10-90 % 0.06-0.27, varying about 4 times over the maze),
  while the agent takes step_scale = 0.5 as a step. The tries' places (0.25) then span 1 to 4 real steps. What rests
  on the disc is one global step length in observation units.
  Layout-01, 4,000 steps, seeds 0 and 1 batched, same code:
  - `embedded-noisy` (`20261129-105113`): J^record 0.188 / 0.191, J 0.372 / 0.362, C 0.83 / 0.88;
  - plain (`-105122`): 0.005 / 0.005, 95 % of F at 1,311 / 1,119.
  Curved observation + actions on layout-01 requeued as seeds 0 and 1 alone (396, 397).
- **Local scale** (partner 3, from the lead; `work/stage1-rows` 0db6ecd, `--local-scale`, opt-in, bit-identical off).
  Early tries', excursions' and ground tries' places span half a step measured near them from the kept steps, and
  the graph's scale counts a step by its action's length. Probe: `embedded-curved`, layout-01, seeds 0 and 1
  batched, 4,000 steps (398), against curved-obs-01-s01 (C 0.28 / 0.80). Partner 2's `--places learned` (395) is the
  other arm. Prediction: seeing at least 0.9 on both seeds.
  Curved observation alone on layout-03, seed 0, 12,000 steps (`20261129-105439-curved-obs-03-s0`): J^record 0.296,
  J 0.335, C 0.29 (plain 0.020; curved observation and actions 0.397 / C 0.11).
  Layout-01, 4,000 steps: curved observation + actions, seed 0 (`20261129-105659-curved-both-01-s0`) J^record
  0.243, C 0.18. Partner 2's `--places learned` on the curved observation (`-105614`, seeds 0 and 1): 0.169 / 0.055,
  C 0.46 / 0.58, against the curved base's 0.225 / 0.015 and C 0.28 / 0.80.
  **Result** (`20261129-105942-local-scale-curved-01-s01`, `embedded-curved`, layout-01, seeds 0 and 1 batched,
  4,000 steps, `--local-scale`): J^record 0.006 / 0.006, J 0.076 / 0.081, 95 % of F at 1,256 / 1,451. The prediction
  held: the plain maze's level (0.005 / 0.005, 1,311 / 1,119) under the curved embedding, against the curved base's
  0.225 / 0.015 (C 0.28 / 0.80) and `--places learned`'s 0.169 / 0.055 (C 0.46 / 0.58).
  Curved observation + actions on layout-01, seed 1 alone (`-105916`): J^record 0.229, C 0.39 (seed 0: 0.243, C 0.18).
  Queued at 11:03 from `work/stage1-rows`: local scale on the plain maze (no harm; layout-01, seeds 0-1, 4,000;
  399), on the curved observation at layout-03 (seed 0, 12,000; 400), on curved observation + actions at layout-01
  (seed 0, 4,000; 401).
  Partner 2 recorded `--places learned` on the curved observation as finding 240 (`work/p2-dev` e0a6848): mixed, not
  a fix; seeing at step 250 is C 0.18 / 0.32 with or without it, as the early tries still use raw places.
  No-harm check (`20261129-110343-local-scale-plain-01-s01`, plain maze, layout-01, seeds 0 and 1 batched, 4,000
  steps, `--local-scale`): J^record 0.005 / 0.005, J 0.010 / 0.010, 95 % of F at 1,328 / 1,327, the person's level at
  1,811 on both; against plain-01-s01-p3lm 0.005 / 0.005, 95 % at 1,311 / 1,119. Passes the rule; seed 1's seeing is
  1.19 times, at its edge.
  Layout-03 (`20261129-110343-local-scale-curved-03-s0`, `embedded-curved`, seed 0, 12,000 steps, `--local-scale`):
  J^record 0.086, J 0.121, all of F seen (95 % at 1,685); against the curved base 0.296, C 0.29 and plain 0.020.
  Seeing restored, reaching a third of the curved base's but 4 times plain's.
  Default checks queued at 11:15 from `work/stage1-rows`, seeds 0-1 batched each, with same-code bases (local scale
  off): noise, layout-01, 4,000 (402 / 403); the door, layout-01, 12,000 (404 / 405); headwind, 12,000 (406 / 407).
  Curved observation + curved actions, layout-01, seed 0, 4,000 steps, `--local-scale`
  (`20261129-110634-local-scale-curved-both-01-s0`): J^record 0.124, J 0.189, C 0.98 (95 % at 2,597); against the
  same without local scale 0.243, C 0.18. Seeing restored; reaching halved but far from plain's 0.005: the curved
  actions remain.
- **L10** (partner, offline, stopped at wind-down). box3 oracles on `box3-nd` seed 0 at 12,000 (finding 117): as acted
  0.202, exact step 0.190, true legs 0.144, wall list removed 0.246, true legs + wall list 0.201. Not finished: search
  over the true time (would say whether the 3-D action candidates limit reaching) and box3's learned / true ratio; the
  job was stopped before it got a slot.

## Partner's final summary (2026-11-29, wind-down)

Default now (merged into main):
- The graph's scale on the moved coordinates; LRTA*'s missed moves and bound_by_length likewise (finding 100).
- Places of early tries and excursions over the moved coordinates (103): the noise maze sees as the plain maze.
- Untrusted weight 20 in the smooth T (104): layout-02's level at 2,284 steps against 12,000.
- Edge cleanup (in each build, from the stores) and joined legs (111 to 113): layout-03 J^record 0.166 → 0.026 over
  three seeds at 12,000, within the reference level (9.80e8 per step); no loss on layouts 01 / 02, the door, noise,
  headwind. Off where actions move nothing (the cars, no-hints, embedded), so not tested there and no gain there.
- Direction classes in n dimensions (116): in the plane bit-identical; in box3 the agent explores the whole box (95 %
  of F at 8,519 / 10,736 against 7-14 % seen), J^record 0.26 against 0.34-0.38.

Opt-in, with evidence:
- `--area-graph --area-landmarks` (102, 105): layout-02 asked for areas 0.179 → 0.006, plain 0.028 → 0.005; the
  Dubins car worse (0.012 → 0.059), so off by default.
- `--scale-observed` (114, 115): right early scale; helps acting early on stored networks (0.447 → 0.302 at 371), no
  gain in training.

Refuted (findings kept): learned places for excursions (101), crowded tries as a default (107), rate x4 / model on
the action / kept corrections on layout-02 (106, 108), raising places not left (109), the early guard for joined legs
(113), denser builds over budget and looser cut rules (115).

Open:
- Layout-03's slow seeds: the cleaned graph's age between builds (0.103 against 0.060 recut, 115); the stream rule's
  misses (never-passed long walls, thin walls) and true edges cut by detours.
- The early phase: the graph's scale is unmeasured until about step 820 (114); joined legs cost layout-01 and the
  noise maze the person's level early (1,811 against 820).
- Higher dimensions: box3's reaching is far from the level (0.26); its learned time is short more generally than
  across walls (117), the wall list does not transfer, true legs help a third; acting grows with n (1.06e9 per step on
  box3: partner 2's added search directions and the classes' 2 n^2 columns), over the reference level. Whether the
  action candidates limit in 3-D is untested (L10).
- Everything that tells nearness by position (places, cleanup, joined legs, seen directions) leans on
  `moves_observation`; without that hint those parts are off.
  Default checks (seeds 0-1 batched, same-code bases with local scale off): noise layout-01 4,000 J^record 0.007 /
  0.007 against 0.006 / 0.006, 95 % at 1,334 / 1,327 against 1,311 / 1,261 (pass); the door layout-01 12,000 0.006 /
  0.007 against 0.004 / 0.006 but 95 % at 1,965 / 1,750 against 1,114 / 1,379 (fails seeing); headwind 12,000 0.027 /
  0.041 against 0.013 / 0.017 (fails). Opt-in. Finding 315 on `work/stage1-rows` 48fa63d.
- **embedded-blob** (partner 3, from the owner; `work/p3-lm` aa2571e, merged with main and 0db6ecd): the position
  as 12x12 brightnesses exp(-|p - c|^2 / 2 w^2), other coordinates kept; exact readback by least squares on the log
  brightnesses. Width w one step, not half: at half a step the centres (2 steps apart on layout-01) are 4 w apart,
  an image's norm swings 0.07 to 0.88 between centres and the 3 w / 10 w distance ratio spreads 0.26 to 2.33
  (aliasing, not saturation); at one step the norm is 0.76 to 1.01 and the ratio 0.88 to 1.33. Queued: layout-01,
  seeds 0-1 batched, 4,000, without (408) and with `--local-scale` (409).
  **Result** (layout-01, seeds 0-1 batched, 4,000 steps): without local scale (`20261129-112051-blob-01-s01`)
  J^record 0.043 / 0.047, J 0.218 / 0.245, 95 % of F at 961 / 1,052; with `--local-scale` (`-111831-blob-local-01-s01`)
  0.051 / 0.039, J 0.204 / 0.210, 95 % at 1,076 / 976. Plain: 0.005 / 0.005, 95 % at 1,311 / 1,119. Seeing is
  faster than plain's; reaching is 8 to 10 times worse and the local scale does not change it (the blob's steps are
  near one length everywhere). J far above J^record: the acting misses goals it is near.
  Why (offline, seed 0, `partner3/blob_acting.log`): the acting comes within a step of 98 % of goals (closest
  median 0.11 steps) but ends within 0.1 of only 6 % (plain 98 %); the learned time orders 94 % of pairs 2+ steps
  apart; the step model learned nothing (image error / image change 0.98; plain maze 0.14). Runs, layout-01, seeds
  0-1, 4,000: measured Fourier 0.043 / 0.047 is the best arm; floored (relative to the largest change, 0.1)
  0.046 / 0.056; Fourier over the declared bounds 0.060 / 0.081; no Fourier 0.080 / 0.090. Plain maze with the floor:
  0.005 / 0.005, 1,311 / 1,119 (as without).
  **Owner's question, Gaussian attention on the blob** (`partner3/blob_step_models.py`, `.log`, `_3000.log`):
  refitted on blob-01-s01's experience, same data and gradient steps, image error / change (1 = no move): at 750
  steps plain 0.97, measured Fourier 0.99, floored 0.99, attention (256 keys, learned diagonal precisions, locally
  linear values) 1.03; at 3,000 steps 0.82, 0.86, 0.88, 1.04. Not better; no model learns the blob in the budget.
  The measured frequencies blow up on dark pixels (to 2e7) at no measurable cost; a floor at 0.003 of a
  coordinate's range would change no other world (least shares 0.0058 to 0.19), one relative to the largest
  change would change the noise maze. Floor commit reverted on `work/stage1-rows`. Finding 316 written there.
