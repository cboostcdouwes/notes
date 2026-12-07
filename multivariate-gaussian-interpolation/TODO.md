# TODO — multivariate-gaussian-interpolation

Essential items only. Everything earlier (past sessions, done items, stage 0/1 history, attention-critic, GCSL/WGCSL,
cleanup candidates) is in [TODO-archive-2026-12-02.md](TODO-archive-2026-12-02.md).

## Session state (the work list of `PLAN.md`, *A session*: read at every start, brought up to date at every end)
- **Next session (state at 2026-12-04 ~04:20, session `item0-1204`).** Read first: `scratch-2026-12-04/` (`plan.md`, `A-still-encoder.md`, `B-one-ms.md`, `C-imagined-explorer.md`, `findings-draft.md`); `APPROACH.md` stage 2 item 0; `stage2-explorer-achiever-design.md`.
  - The cards' work is committed and merged (2026-12-04: e340ba6, 0872f12, 21378de; merge be2a917). Agents start from the repository root from now on (the commit hook reads the session's working directory). First: `FINDINGS.md` 545–551 from `findings-draft.md`, and `APPROACH.md` *Where it stands*.
  - Where it stands: LGE's low-density goal selection beats steer's one-step gain or ties on every development environment and on headwind (finding draft 550): make it steer's default (`--goal-score density`). Finding 542 is seed noise (546); online claims need 8 distinct seeds on one device, fixed seeds per process (545). Imagination through the ensemble adds nothing (549). Acting fits 1 ms compiled with learning in a thread (551). Under momentum every steer variant stays below the uniform random policy; the gap is uneven steps over cells (548).
  - Then: (1) rerun the open steer comparisons on density goals at 8 seeds; (2) momentum: the goal-conditioned policy (75 % of paths dropped) and the spread of steps over cells; (3) dubins: `Run.cell_scores` runs out of GPU memory at 4 seeds a process (chunk it); (4) the achiever (design build step 3) on density goals, with the owner's requirements; (5) timing on an idle machine with the learner thread pinned to other cores.
  - Live page: `gcrl.long_runs` shows every long command (the owner's rule of 2026-12-02); the page runs from main and restarts itself on merges. Queue waits: `uv run runs queue wait ENTRY ...`.
  - Session of 2026-12-03 01:25–08:50 done; kept from it: worktrees `infogain`, `sprite-freeze` (failing test a15cf26, unmerged; finding 528) and two untracked `sprite-freeze-probe` records in main. Open for the owner: NAVIX's one-action-per-step rule.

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
