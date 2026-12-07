# Time per activity, per session

Kept on the user's word of 2026-11-25 ("keep a running list of time spent for each type of activity"). Times are
wall-clock from `date`, rounded to the minute. Activities: *orientation* (reading the work list, rules and code at
the start), *design* (deciding how an item is built or measured), *tools* (code and tests of the package),
*runs* (machine time a run takes while waiting on it), *analysis* (reading results), *writing* (READMEs, findings,
work list), *upkeep* (merges, clean-up).

## 2026-11-25, 22:01: stage 0, step 9 (the explorer)

| From | To | Activity | What |
|---|---|---|---|
| 22:01 | 22:02 | orientation | notes `CLAUDE.md`, `PLAN.md` *A session*, `TODO.md` *Session state*, environment code |
| 22:02 | 22:04 | design | how the explorer moves and when a side counts as blocked; worktree `explorer` |
| 22:04 | 22:07 | tools | `gcrl.explorer`; a trace found it stranded in a wall cell after a step turned around a corner; fixed by walking back |
| 22:07 | 22:08 | tools | eight tests, `uv run gcrl explorer` |
| 22:08 | 22:09 | runs, writing | layouts 01 to 03, two seeds (seconds); maze README *Stage 0, step 9*, package README, finding 25 |
| 22:09 | 22:10 | analysis | step 8's leftover: the interval time-to-goal's sort, timed against a dense layer on one core |
| 22:10 | 22:12 | tools | a sort-free union length: checked against an exact merge and finite differences; committed step 9 |
| 22:12 | 22:17 | tools, runs | the union length in the package with three tests; step 8's CPU timing again (about 2 minutes); canaries stored again |
| 22:17 | 22:19 | writing | finding 24, the starting point's count, the package README; two commits |
| 22:19 | 22:21 | design | step 10: where the package assumes the observation is the position (nowhere but names); variants as wrappers |
| 22:21 | 22:25 | tools | `noise`, `television`, `random-step` variants, the setting `variant`, nine tests (one found the variants drew other starts than the plain maze) |
| 22:25 | 22:29 | tools | the variants' keys passed on unchanged; the tests compiled (4 minutes to 17 s) |
| 22:29 | 22:31 | runs, writing | the explorer on the noise variants; maze README *Stage 0, step 10*; notes |
| 22:31 | 22:32 | tools | close-out check: the CPU timing script used a second time, so `python -m gcrl.operations` with two tests |
| 22:32 | 22:34 | design, tools | step 11's tool: one gradient step per K advances, collecting and learning built and counted apart; commit of step 10's variants |
| 22:34 | 22:35 | tools | two tests; canaries unchanged; best agent in stage 1's condition counted at 8.1 × 10^8 per step; commit |
| 22:35 | 22:50 | runs | step 11's three runs, 4.5 minutes each; meanwhile the work list and the door's design |
| 22:46 | 22:56 | analysis | the two first runs, then the third (two waits that looked in the wrong folder cost a few minutes) |
| 22:56 | 22:58 | writing | maze README *Stage 0, step 11*, finding 26, work list; commit |

Totals (minutes, rounded; overlapping runs counted once under *runs*): orientation 1, design 5, tools 19,
runs 15, analysis 11, writing 6.

Testing and verification, counted afterwards from the session (the table above files it under *tools*): about 15
minutes waited on, a quarter of the hour. Waiting for tests: the variant tests twice before they were compiled
(4 and 3.7 minutes), the canaries three times (about 4 minutes), smaller test files (about 1 minute). Checking the
sort-free union length against an exact merge and finite differences: about 2 minutes. Two full suites ran in the
background beside other work (about 8 minutes, not waited on). No run was a confirmation.

## 2026-11-25, 23:01: the merge and the one-way door (stage 0, step 10), on the user's word

Testing is its own activity from here on.

| From | To | Activity | What |
|---|---|---|---|
| 23:01 | 23:03 | upkeep | merge of `work/explorer`; the testing time of the session before, counted afterwards |
| 23:03 | 23:08 | design | the door's place, step and directed distance; the maze geometry read |
| 23:08 | 23:09 | tools | `gcrl_maze.door` |
| 23:09 | 23:10 | testing | six tests on a small map with one loop (12 s) |
| 23:10 | 23:11 | tools, design | the variant; `layout-02` had no corridor on a loop: passages of any width; four layouts have no loop at all |
| 23:11 | 23:12 | testing | three tests through the interface; a check that the test's walk reaches the door (it does, twice) |
| 23:12 | 23:16 | testing | the whole suite with the canaries (3.7 minutes); READMEs written meanwhile |
| 23:16 | 23:17 | writing | commit, work list |

Totals: design 6, tools 3, testing 6 (of them 4 waiting on the full suite), writing 2, upkeep 2.

## 2026-11-25, 23:18: trying the variants in the game (`--try-out`, `--variant`), on the user's word

| From | To | Activity | What |
|---|---|---|---|
| 23:18 | 23:20 | upkeep, design | merge of `work/door`; how the game steps and scores |
| 23:20 | 23:24 | tools | `variant_from_params`; the session through a variant's environment; drawing; the two flags |
| 23:24 | 23:27 | testing, tools | four tests; they imported main's packages: pytest declared for the root project |
| 23:27 | 23:29 | testing | the game's and the variants' tests; frames of each variant rendered and looked at; the gauge made readable |
| 23:29 | 23:30 | writing | the game README, commit, notes |

## 2026-11-25, 23:50: stage 1, a session of four hours

Testing is its own activity.

| From | To | Activity | What |
|---|---|---|---|
| 23:50 | 23:51 | orientation, writing | stage 0 closed in the notes; the change to question 1 in `APPROACH.md` and why |
| 23:51 | 23:53 | analysis | why the time-to-goal is too long: stored experience against the true time and the data's shortest path |
| 23:53 | 23:55 | tools | a multiplier on the time-to-goal's bounds |
| 23:55 | 23:58 | testing | its tests (two rewrites: the first two did not break a bound in time); canaries |
| 23:58 | 23:59 | writing, runs | question 1's section in the maze README; the multiplier runs started (once more: a label with a dot) |
| 23:59 | 00:01 | tools | the truth swaps as parts and environment fields |
| 00:01 | 00:02 | testing | seven tests (test points first inside walls); canaries |
| 00:02 | 00:03 | runs | the swap chains started |
| 00:03 | 00:05 | analysis, design | question 2's first measurement (the store forgets half of what was seen); question 2's remedy after question 3 |
| 00:05 | 00:07 | tools | novel goals, curiosity, newness; the time-to-goal as a matrix |
| 00:07 | 00:10 | testing | five tests; the count test restated for acting's new meaning; canaries; commit |
| 00:10 | 00:12 | analysis | the runs' progress (slow side by side); curiosity counted at 1.57 × 10^9, over the level |
| 00:12 | 00:15 | tools, testing | every state embedded once, 16 candidates, 64 sampled: 9.8 × 10^8; tests, canaries, commit |
| 00:15 | 00:16 | runs, writing | question 3's section; its runs started |
| 00:16 | 00:17 | tools, analysis | a script for the runs' results; the sign without the truth (gap 0.44 to 0.51 on the learned pair) |
| 00:17 | 00:18 | analysis | question 2's interference test: plain, Fourier first layer, Gaussian attention |
| 00:18 | 00:20 | analysis | the multiplier run: full steps 1.01 to 1.03, the learned time 1.08, the sign's gap 0.06; curiosity's first layout |
| 00:20 | 00:21 | writing | findings 27 to 30; the maze README |
| 00:21 | 00:23 | tools, testing | the reference (`--exploring random`); tests; canaries; two commits |
| 00:23 | 00:24 | runs, writing | the race's budget; its two chains started |
| 00:25 | 00:26 | runs | the reference chain started again (a commit had found nothing: a run had swept the edit into its code) |
| 00:26 | 00:29 | tools, testing | the score per step of travel, in its own working tree; a test of its rule; canaries; commit |
| 00:29 | 00:41 | runs | waiting: seven runs share the GPU |
| 00:41 | 00:42 | writing | the work list |
| 00:42 | 01:05 | runs | waiting for the first swaps (three waits) |
| 01:05 | 01:07 | analysis | curiosity on layout-01 against the agent without it; question 2's first test started (keep every step), its section after the run had begun |
| 01:07 | 01:09 | analysis | the swaps and the first race runs on layout-01: both truths together stand still (NaN policy) |
| 01:09 | 01:13 | testing, tools | a failing test, then a length with gradient 0 at zero in the geometry; geometry, door and swap tests; canaries |
| 01:13 | 01:14 | upkeep, runs | the fix merged into `work/stage1`; both truths and the learned baselines started again |
| 01:14 | 01:17 | analysis, writing | the rate 1.0 multiplier; exact steps to each level of seeing from stored positions; the README |
| 01:17 | 01:20 | tools | `--rest-every` in the `scores` tree |
| 01:20 | 01:29 | testing | its tests twice (a deprecation warning showed `~False` used as a mask; fixed); canaries; commit |
| 01:29 | 01:31 | writing | `APPROACH.md` (question 2's remedy after 3's first score; candidates for 3 and 7) and its reasons |
| 01:31 | 01:40 | testing, runs | the full package suite with canaries in the background (13 minutes beside the runs); waiting |
| 01:40 | 01:42 | analysis | curiosity on layout-02: the person's level reached for the first time in stage 1's condition |
| 01:42 | 01:44 | writing | question 3's results, finding 31 |
| 01:44 | 01:53 | testing | the maze package's and the experiments' tests in the background; waiting |
| 01:53 | 01:57 | tools, testing | the maze tests died beside the runs (second time): the GPU grab turned off in their conftest; 56 passed |
| 01:57 | 01:58 | analysis, writing | question 2's first test: keeping every step does not help (finding 32) |
| 01:58 | 02:00 | analysis | the race on the noise mazes; the exact time on layout-02 |
| 02:00 | 02:21 | runs | waiting for the learned agent on layout-01 (three waits) |
| 02:21 | 02:22 | analysis, writing | the swaps on layout-01 against the learned agent; curiosity on layout-03; README and findings 31 and 33 |
| 02:22 | 02:24 | runs | two more tests started: the multiplier on layout-01 with resets, curiosity that never rests |
| 02:24 | 02:27 | upkeep | the stopped run removed with `runs remove`; my uncommitted `APPROACH.md` edit in main found and committed |
| 02:27 | 02:43 | runs | waiting (two waits) |
| 02:43 | 02:45 | analysis, writing | the exact step on layout-02; the race on the television and the random step; findings 33 and 34 |
| 02:45 | 02:48 | analysis, writing | both truths on layout-01 after the fix; never resting (finding 35); `APPROACH.md` and its reasons |
| 02:48 | 02:51 | upkeep, testing | `work/scores` into `work/stage1` into main; canaries on main; the `scores` tree removed |
| 02:51 | 02:53 | writing | machine time per question; the work list |
| 02:53 | 03:01 | runs | never resting queued on layouts 02 and 03 and the noise mazes (detached); waiting for the multiplier on layout-01 |
| 03:01 | 03:06 | writing | the exact time on layout-03; the time log's totals; the report |

Totals, 23:50 to 03:06 (minutes, mixed rows split evenly, rounded): waiting on runs 80, testing 43 (of it 18 waiting on
full suites beside the runs, and 9 on a test run twice for a warning), analysis 22, writing 22, tools 17, upkeep 6,
design 2. Runs side by side kept the GPU full from 00:03 on; the multiplier on layout-01 and about a dozen runs were
still going at the end.
| 03:06 | 03:15 | analysis, writing | never resting at its end; the multiplier on layout-01 against the learned agent and the exact time: the time-to-goal gets work |

## 2026-11-26, morning, ending 08:50: the last runs and question 1's close-out, on the user's word

Start times were not taken with `date`; the rows give the order and rough minutes.

| Minutes | Activity | What |
|---|---|---|
| 5 | analysis | the never-resting runs on layouts 02 and 03 and the noise and television mazes against the resting runs |
| 5 | writing, tools | maze README, finding 35, `APPROACH.md`; `rest_every` 0 the default; curiosity tests (2 minutes); commit |
| 2 | upkeep | the `stage1` tree and branch removed; work list |
| 5 | design | which scratch scripts become package parts (`results`, `check`) and which are deleted |
| 8 | tools | `gcrl.checks`, `runs.experience`, the two commands; checked against the scratch scripts on `bound-rate-01` |
| 9 | testing | nine tests (one expectation of mine wrong); the whole package with canaries (6.7 minutes) |
| 3 | upkeep, writing | merge, tree removed, scratch scripts deleted, work list |

## 2026-11-26, 23:21: stage 1, a session of four hours (theory with the user while runs go)

Times from the session's transcript. From 00:22 to 14:19 nothing ran: the session waited for the user.

| From | To | Activity | What |
|---|---|---|---|
| 23:21 | 23:23 | orientation | notes, work list, `APPROACH.md`, findings; how the policy is trained |
| 23:23 | 23:48 | theory, waiting | which theory is most prudent next (the acting part); waiting for the user |
| 23:48 | 23:52 | design | how it fits a four-hour session; `PLAN.md`'s *A session* |
| 23:52 | 23:55 | runs | four `--per-travel` runs of 200,000 steps started (too many and too long: finding 36, memory) |
| 23:55 | 00:03 | theory, waiting | theory while the runs went; a subagent refused by the permission check |
| 00:03 | 00:05 | analysis, writing, upkeep | runs stopped on the user's word; per-travel dropped (finding 36); tree removed; commit |
| 00:05 | 00:09 | writing | why four long runs were not needed; memory on run length; the subagent refused again |
| 00:09 | 00:14 | tools, analysis | `gcrl acting` built and run on nine stored runs: the time-to-goal is the limit (finding 37) |
| 00:14 | 00:16 | writing | question 1's table, finding 37, `APPROACH.md`, plan history |
| 00:16 | 00:19 | tools, testing | the Fourier first layer (`--time-fourier`), its tests, canaries; commits; question 7's section |
| 00:19 | 00:22 | runs, testing, theory | two Fourier runs (40,000 steps, 4.5 minutes each); the full suite (133 passed); a distribution policy and the cost of search |
| 14:19 | 14:24 | writing | what the session achieved |
| 14:24 | | upkeep, analysis, writing | the `Agent` permission; search scores of the Fourier runs; question 7's result; the gradient method recorded; work list; report |

## 2026-11-27, 14:41: stage 1, a session of four hours (to 18:41): the time-to-goal taught through the step model

| From | To | Activity | What |
|---|---|---|---|
| 14:28 | 14:41 | tools, testing | `runs wait` (the stuck wait of the last session), its tests; the full suite in the background |
| 14:41 | 14:44 | orientation, design | the parts' wiring; the consistency term's design (target 1 + least next d, pairs with a target of at least 2) |
| 14:44 | 14:47 | tools | `--model-consistency`; the parts' updates see every part's state |
| 14:47 | 14:50 | testing | first test too slow (unjitted) and wrong: d = 0 for most toy pairs, no gradient; probes; rewritten as a comparison; canaries as stored |
| 14:50 | 14:52 | runs | a control and weights 1 and 10 started (40,000 steps, layout-01, resets, seeds 0 and 1); `runs wait` then `gcrl acting` queued |
| 14:52 | 15:00 | runs, testing | waiting on the runs; the package's tests (148 passed) |
| 15:00 | 15:03 | tools, analysis, testing | `gcrl waste`: search over the plain network's time wastes 3 to 4 times as much with a wall in the way; tests |
| 15:03 | 15:05 | analysis | the term's search scores: below the person's level at 40,000 steps (finding 39); its cost; waste halved behind walls |
| 15:05 | 15:06 | runs | layout-03 control and term; 4 and 2 actions on layout-01 |
| 15:06 | 15:11 | tools, testing | the owner's side ideas: `--model-bounds` (no recursion), its test (first premise wrong: steps start short; the push on); canaries |
| 15:11 | 15:12 | runs, writing | the bounds arm started; README, finding 39, `APPROACH.md`, plan history |
| 15:12 | 15:14 | runs | the term and a control in stage 1's condition on layout-01 |
| 15:14 | 15:24 | tools, testing | `--act-by-search` (the searcher moved to `actions`; scores and stored act through the acting policy); a test premise wrong twice (goals within a step, random actions at 0.3); canaries |
| 15:24 | 15:29 | tools, testing, runs | the owner's ring question: `--bound-by-length`, its test (a name clash fixed), canaries; its run started |
| 15:29 | 15:30 | analysis | the term in stage 1's condition: search at 0.017 and 0.012 at 40,000 against 0.050 and 0.045, at 2.4 × 10^9 operations |
| 15:30 | 15:31 | analysis, runs | the five runs: recursion helps, bounds alone do not, 4 actions suffice, layout-03 no gain at 40,000; the long layout-03 run and stage 1 acting by search started |
| 15:31 | 15:32 | analysis, writing | the length bound does not help (finding 42); README, findings 40 to 42, `APPROACH.md` |
| 15:32 | 15:36 | design, writing, analysis | prioritized replay sized (priorities per stored state, about an hour); work list; the stored layout-03 control scored at its evaluations |
| 15:36 | 15:44 | runs | waiting on the long layout-03 run and stage 1 acting by search |
| 15:44 | 15:46 | analysis | acting by search: the agent at the level by 40,000 steps; layout-03 at 120,000: no clear gain; long routes remain |
| 15:46 | 15:52 | tools, testing, analysis | question 4's first test: `gcrl.graph`, `gcrl graph ID`; tests; search over the graph's time 0.010 on layout-03 |
| 15:52 | 15:58 | analysis | the graph across runs, early evaluations, radii: layout-01 in stage 1's condition at the level by step 4,132 |
| 15:58 | 16:02 | testing, writing | two tests out of memory beside another session's tests (GPU): the waste check in chunks; README, finding 43, `APPROACH.md`, plan history |
| 16:02 | 16:08 | tools, testing | the graph as a part the learner keeps (`--graph-landmarks`, `--graph-every`), acting over it; a shadowed name fixed; tests; canaries |
| 16:08 | 16:11 | runs, testing | first start failed (the scale stored without its member axis); fixed with a test through the storing path; record removed; started again |
| 16:11 | 16:13 | writing | the run's stop criterion and prediction in the README |
| 16:13 | 16:18 | runs | waiting on the graph agent on layout-01 |
| 16:18 | 16:20 | analysis, runs | layout-01: the agent at the level by 3,939 and 4,676 steps as predicted; layouts 02 and 03 started |
| 16:20 | 16:32 | tools, testing | the recorded 2.5e9 operations wrong: the build counted at every gradient step with its loops once; counted by hand (1.29e9); layout-03 died out of memory in scoring beside another session's work: scoring in chunks for graph actors; canaries |
| 16:32 | 16:36 | runs, analysis | layout-02: level by 10,110 and 7,176 (seeing the limit); layout-03 restarted; counts of smaller agents; an at-budget agent (8.1e8) started |
| 16:36 | 16:42 | runs, writing | waiting; README for layout-02 and the count |
| 16:42 | 16:43 | analysis, runs | the at-budget agent: seed 0 misses (seeing slowed); smaller networks counted and started; layout-03: 0.33 and 0.29, seeing 85 and 79 % |
| 16:43 | 16:45 | writing, upkeep | README; three working trees and branches removed |
| 16:45 | 16:49 | runs, writing | waiting; findings 44 and 45 (the count's error, which records hold it) |
| 16:49 | 16:52 | analysis, runs, writing | smaller networks: (200, 150) at the level from 6,046 in both seeds at 5.0e8; new seeds and layout-02 started; README |
| 16:52 | 16:56 | writing, runs | `APPROACH.md`, plan history (smaller networks before fewer gradient steps); waiting |
| 16:56 | 17:00 | analysis, runs, writing | new seeds: 3 of 4 at the level by 8,300; layout-02 seed 0 stalls seeing at 79 % (circling); small networks without the graph started; README |
| 17:00 | 17:01 | analysis, writing | without the graph the small agent's seed 0 also stalls (72 %): the small networks, not the graph; work list |
| 17:01 | 17:06 | tools, testing, runs | `--no-policy-training` (an agent acting by search never asks its policy): 9.9e8 at full size; test, canaries; layouts 01 and 02 started |
| 17:06 | 17:23 | runs, writing | waiting on the no-policy runs (slow: the GPU shared); README |
| 17:23 | 17:24 | analysis, runs | the no-policy runs repeat the graph runs to 6e-8 at 9.9e8 (finding 46); layout-03 for 40,000 steps started |
| 17:24 | 17:30 | writing | close-out: README, findings 46, `APPROACH.md`, plan history, work list, machine time |
| 17:30 | 17:48 | testing, runs | the package's tests (172 passed, 25 minutes beside the run and another session); waiting on layout-03 |
| 17:48 | 17:51 | analysis, writing, upkeep | layout-03 at 40,000: 0.086 and 0.125 as predicted; README, work list; another session's uncommitted work in main left alone; the last working tree removed; report |

Totals, 14:41 to 17:51 (minutes, mixed rows split evenly, rounded): tools 50, waiting on runs 45, analysis 30, testing 30,
writing 25, design 5, upkeep 5. About 50 minutes of the four hours were left unused: the next item, seeing on
layouts 02 and 03, is what another session was building in main at the same time (`goal_on_arrival`).

## 2026-11-28, 22:20: ideas where the agent fails, a session to at least 12:00 (plan in `TODO.md`)

| From | To | Activity | What |
|---|---|---|---|
| 22:20 | 22:24 | start, runs | records, fast tests twice (10.9 s warm), working tree `ideas`; batch 1 (plain, noise, layout-03); noise crashed |
| 22:24 | 22:28 | tools, testing | the moved-coordinates fix, test first, merged; builder agents for own actions and the run queue |
| 22:28 | 22:34 | analysis, tools | I5 offline: the time is the limit; capacity agent; I1 landing rule, search lengths, carried goal maps, learned places |
| 22:34 | 22:43 | analysis, tools, runs | rescores; probes I2b, I4, layout-03 every step; guard narrowed; graph-free copy at launch; merges; area LRTA*; own actions under goal maps |
| 22:43 | 23:05 | tools, coordination | queue and live page restarted; persistent partners 1 and 2 started (owner's word); cards shared |
| 23:05 | 23:43 | coordination, merges | partner 3 started; findings 80-99; merges into main as branches passed their tests |
| 23:43 | 00:10 | coordination, design | `gcrl continue` delegated and merged; tangent partner 4 started on the owner's word; untrusted 20 default |
| 00:10 | 02:00 | coordination, merges, tools | queue retries on GPU OOM; live page fix; record commits wait for merges; measured Fourier step model default; answers to the owner (Gaussian attention, cones, polygons, stage 2 ideas, Celeste) |
| 02:00 | 04:31 | coordination, merges | time rate default; chaos on layout-03 found; cells and joined legs in training; partners' API limit pause 03:10-03:28 |
| 04:31 | 09:12 | lost | the machine ran out of memory; systemd stopped VS Code's scope with all sessions, the queue server and runs |
| 09:12 | 09:35 | recovery, tools | cause found (kernel log); queue and live page as systemd units, offline slice capped at 10G; partners resumed; 22 stranded runs closed; queue closes failed runs; results skip unevaluated runs |
| 09:35 | 10:01 | coordination, merges | edge cleanup + joined legs default; owner: work until 12:00, not wind down; rebalanced two partners to failing variants (owner: plain maze already good) |
| 10:01 | 11:15 | coordination, tools, design | owner: generalize to higher dimensions, then "overfit on the maze"; box3/box4, n-D classes and search, curved/noisy/blob embeddings, local scale, landmark cells; viewer fix for boxes and embeddings; queue to 2 slots; offline slot wrapper |
| 11:15 | 11:45 | wind-down | partners 1, 2, 4 stopped on the owner's word; last merges; 32 merged worktrees removed; blob probes (partner 3) |
| 11:45 | 12:00 | writing | README outcome, `TODO.md`, time log, report |

## 2026-12-01, evening to 2026-12-02 03:40: tests to 10 s, then stage 2 item 0 (a session of four hours from 23:39)

| From | To | Kind | What |
|---|---|---|---|
| ~21:00 | 23:39 | planning, tools | session plan for goal 2; owner decisions (canaries rewritten, four closed); tests: one process on one core, testmon, the compile cache by last use, two partners' speed-ups, 143 tests to slow (8.0 s) |
| 23:39 | 00:10 | start, coordination | working trees, three partners started (operation count, NAVIX, the maze as a picture) |
| 00:10 | 00:50 | analysis, runs | the map under screen noise: diagnostics, hold margin and predictive code refuted |
| 00:50 | 01:00 | tools | the owner's new rule: long commands on the live page (`gcrl.long_runs`), merged; partners told |
| 01:00 | 02:20 | runs, merges | near tries, follow, inverse metric, refresh; generalisation to tree-10 and momentum fails; partners' reports, two of them blocked from committing; the count merged |
| 02:20 | 03:40 | runs, writing | paired tree-10 checks at the cheap setting (refresh, radius); findings 520-525, README, `APPROACH.md`, this list |

## 2026-12-03, 01:25 onward: stage 2 item 0 under the 16-D action map, then literature methods (a session of four hours)

| From | To | Kind | What |
|---|---|---|---|
| 01:25 | 01:32 | start, tools, coordination | queue started; `curved-actions` at 16 dimensions on every coverage agent (26 sampled actions for tabular agents, mechanics by world action), merged; 0a queued; agents: 0c coverage score, literature survey (done), 0b information gain, Latent Go-Explore |
| 01:32 | 01:48 | runs, analysis, merges | baselines under the map (tabular agents collapse); 0c merged (`gcrl coverage`); 0a: stage 1's learner fails as controller on both screens, sprite freezes on one action (agent: root cause); owner: 1 ms bound, A-3PO; design note |
| 01:48 | 02:00 | merges, analysis, coordination | 0b merged (information gain ≈ random on the oracle code); next card to its agent (plan-level gain, closed-loop controller); sprite freeze root-caused (raw-screen places under noise), not patched |
| 02:00 | 02:09 | merges, coordination | information gain: steering on z beats random on box3 (0.249 vs 0.218), plan sums do not help; merged; card 3 (steer on the learned code) |
| 02:09 | 02:16 | merges, coordination | Latent Go-Explore committed (agent's commit hit the notes-folder hook) and merged: best mean area on 4 beds, code at chance loss; agent: does the inverse code learn under the map |
| 02:16 | 02:20 | merges, coordination | information gain card 3 merged: steer on the learned code 0.565/0.567 on layout-02 plain/sprite (oracle cells as map); card 4 (φ landmarks, embedding scale) |
| 02:20 | 02:31 | merges, coordination | card 4 merged: steer over landmarks of φ 0.590/0.552/0.311 (layout-02 plain/sprite, tree-10); tanh embedding explains learned > oracle; card 5 (box3, momentum, tanh features, tree-10 seeds 2-3) |
| 02:31 | 02:39 | merges | inverse code under the map measured and merged: it learns (kNN R² 0.97 sprite) but keeps noise at about half a move; default setting memorises noise; regression helps offline only |
| 02:39 | 02:47 | merges, writing | findings drafted (527-533); card 5 merged (tree-10 4/4 seeds above random, box3 above, momentum below; tanh features worse); card 6 (multi-step controller, regressed head) |
| 02:47 | 02:57 | writing, merges | `APPROACH.md` standing and README prepared (`wrapup-1203`); step timing merged: steer's step fits 1 ms compiled, the map's rebuild does not |
| 02:57 | 03:05 | coordination, merges | map-upkeep agent started; card 6 merged (rollout controller does not rescue momentum; regressed code undecided); card 7 (momentum prediction, regressed seeds 2-3) |
| 03:05 | 03:17 | merges, coordination | card 7 merged (momentum: the goal code carries velocity; regressed code leads on sprite over 4 seeds); card 8 (goals that ignore velocity, seeding check) |
| 03:17 | 03:23 | merges, coordination | map upkeep merged (bounded upkeeps lose coverage on tree-10; full rebuild stays); next: rebuild spread over steps |
| 03:23 | 03:32 | merges, coordination | card 8 merged (no goal form rescues momentum; reaching is not the limit there); card 9 (what limits momentum; box3 seeds 2-3) |
| 03:32 | 03:47 | merges, writing | card 9 merged (momentum: random leads in mechanics; box3 3 of 4 seeds above random) |
| 03:47 | 03:52 | merges, writing | spread rebuild merged (stall ended, 0.008 area); findings 527-541 in the wrap-up tree; card 10 (novelty of predicted displacement) running |
| 03:52 | 04:01 | merges, writing, tests | card 10 merged (displacement novelty: momentum and tree-10 up, sprite down); findings 542; `APPROACH.md`, README, TODO, change log written; fast tests 8.4 s at load 1.4 (10-17 s under the night's load); card 11 (novelty against landmarks) |
| 04:01 | 04:23 | merges, writing | card 11 merged (robust novelty forms fail on tree-10); finding 543; card 12 (steer on the picture maze) |
| 04:23 | 04:55 | merges, writing | card 12 merged (picture maze 0.05 below plain with an MLP encoder; conv runs still going, their stop refused); findings 544; wrap-up merged (FINDINGS 527-544, `APPROACH.md`, README); TODO, change log, archive |
| 04:55 | 05:25 | waiting, report | read the conv runs at 05:20 (step 2,150 of 7,344: coverage 0.534 agent, 0.509 walls); session report |
| 08:30 | 08:50 | wrap-up | conv runs found finished at 07:24 (0.656, 0.608), recorded in finding 544 and README; 26 stale wait loops (`pgrep -f` matched itself) and 3 finished agents stopped; TODO updated |

## 2026-12-04, 00:24 onward: stage 2 item 0, cards T, A, B, C (session `item0-1204`, four hours)

| From | To | Kind | What |
|---|---|---|---|
| 00:24 | 00:27 | start, planning | rules read; session named; fast tests; plan cards T, A, B, C; agent rules; three agents started in their own working trees |
| 00:27 | 00:31 | tools | card T: `runs queue wait` (tests first), merged a5995bc |
| 00:31 | 01:29 | waiting | agents run; the hook refuses the agents' commits (left uncommitted for the owner) |
| 01:29 | 02:05 | coordination | A (noise share set by InfoNCE batch; no encoder rescues novelty) → A2 (running latent state, direction novelty: no) → A3 (8 seeds: finding 542 is noise; seed clamp fixed); C (imagined explorer fails, 0.033) → C2 (imagined-return goals tie) |
| 02:05 | 03:24 | coordination | A4 (momentum gap diagnosed: uneven steps over cells); C3/C4 (LGE density goals beat steer or tie on all six development environments, 8 seeds); B (acting in one compiled call 0.44–0.50 ms with learning apart) |
| 03:24 | 03:53 | coordination | B2 (density goals in the compiled acting call, +0.05 ms); A5 (count bonus over latent state and own action: small); B3, C5, A6 started |
| 03:53 | 04:25 | writing, wrap-up | B3 (skip unused ensemble scoring: −0.04 ms; coverage gap unsettled), C5 (density beats steer on headwind; dubins pending); findings draft 545–551; TODO; commit messages saved; run session ended; dubins and box3 seeds left running |
