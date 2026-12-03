# TODO — multivariate-gaussian-interpolation

Essential items only. Everything earlier (past sessions, done items, stage 0/1 history, attention-critic, GCSL/WGCSL,
cleanup candidates) is in [TODO-archive-2026-12-02.md](TODO-archive-2026-12-02.md).

## Session state (the work list of `PLAN.md`, *A session*: read at every start, brought up to date at every end)
- **Next session (state at 2026-12-03 ~04:50; open item: `APPROACH.md`, stage 2 item 0, next steps a-d).** Read first: `APPROACH.md`, *Stage 2* (*Where it stands*, *the order* item 0); findings 527-544; `scratch-2026-12-03/` (`infogain.md` the steering agent cards 1-10, `lge.md`, `inverse-16d.md`, `map-upkeep.md`, `step-timing.md`, `0a.md`, `literature.md`); `stage2-explorer-achiever-design.md`.
  - Where it stands: the steering agent (`coverage_infogain.py`, `infogain-steer --memory landmarks --code regressed`) leads on layout-02 (0.590 plain, 0.571 sprite) and tree-10 (0.309), beats random on box3 (0.252 vs 0.218, 3 of 4 seeds), loses under momentum (0.596 vs 0.632: random tries more world directions per cell, finding 540). Tabular agents collapse under the 16-D map (527). Compiled, the step fits 1 ms (535); the landmark map's rebuild does not, spread over steps it stalls no more (541).
  - Next, in order (`APPROACH.md` item 0): (a) the code's noise first: a code whose standing steps do not move, since every novelty score breaks on the sprite screen (542, 543) and momentum's gap is in the mechanics (540); (b) 1 ms: one compiled step with the spread rebuild and the regressed code, measured on GPU and CPU; (c) the code's noise (half a move) where it limits goals; (d) the explorer-achiever design. Literature still untried: MaxInfoRL-style bonus, CE2/TLDR temporal-distance frontier (`literature.md` ranking 3-4).
  - Still running at the session's end (owner's call, the agent's stop was refused by the permission check and I did not stop them for it): two conv-encoder runs of card 12 (`coverage_infogain.py ... picture-{agent,walls} --encoder conv`, 5 GB caps, CPU, about 1.5 s per step, done around 07:30; logs `scratch-2026-12-03/infogain-c12-picture-*-conv.log`, from worktree `infogain`). They load the CPU (load 20), so fast-test timings are meaningless until they end. Keep worktrees `infogain` (those runs) and `sprite-freeze` (failing test a15cf26 for the raw-screen places, unmerged on purpose; finding 528). Two untracked run records in main, `runs/20261203-0150*-sprite-freeze-probe/`, from that agent's probes. The run queue unit `gcrl-queue` is running and idle.
  - Open for the owner: NAVIX's one-action-per-step rule when none or several thresholded outputs are on (settled later, owner 2026-12-03). Fast tests ran 10-17 s all night under load 7-17 from agents' runs; checked quiet at wrap-up (see the time log).
  - Session of 2026-12-03 01:25-~05:25 (done; was "Next session, planned 2026-12-03").
  - Live page: `gcrl.long_runs` shows every long command (the owner's rule of 2026-12-02); the page runs from main and restarts itself on merges.

## Waiting for the owner
- Momentum's score ignores velocity (a value-iteration truth exists; finding 209); waits until goal 1's momentum work runs.
- Celeste as a later-stage world (lead's answer, 2026-11-29); waits until the small games run.
- Whether seeing becomes a score in `PROBLEM_STATEMENT.md` (the statement compares methods on $J$ only; `PLAN.md` uses seeing).
- No hurry: which Zhang paper was meant on 2026-11-21 (`stage-1-survey.md`, *Which Zhang extended GCSL*); resets as a property of goal 1, other forms of command, goal 2's working measure and test games (`GOALS.md`).

## Tool debt (rule in `CLAUDE.md`; `PLAN.md`, *Keeping the tools sharp*)
- [ ] The viewer tests' stored runs (`experiments/gcrl-maze/conftest.py`, `kept_folder`) delete every other code state's folder in the shared test-folders cache, so parallel working trees rebuild each other's runs. Price: about 45 s per rebuild, at every switch between such trees. Fix: keep the last few states, or one folder per working tree.
- [ ] A working tree made with plain `git worktree add` has no `.venv`, and `uv run --no-sync` there silently runs main's packages. Fix: `uv run runs worktree add NAME` should take a base branch, so it is used for every tree.
- [ ] Slow test `test_checks.py::test_the_search_follows_the_time_to_goal_it_is_given` fails since `0793926` (J^record caps a policy that walks away at exactly 0.5, so `> 0.5` cannot hold).
- [ ] Exact repeats hold only if `gcrl` is imported before JAX first uses the GPU; nothing warns otherwise. Rare; fix at the first workaround: a training-time check of the flag.
- [ ] The `@` import in `CLAUDE.local.md` does not load (still the case 2026-12-02). Price: the project rules are read by hand every session. Fix: not found; the user's setup.
