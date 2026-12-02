# TODO — multivariate-gaussian-interpolation

Essential items only. Everything earlier (past sessions, done items, stage 0/1 history, attention-critic, GCSL/WGCSL,
cleanup candidates) is in [TODO-archive-2026-12-02.md](TODO-archive-2026-12-02.md).

## Session state (the work list of `PLAN.md`, *A session*: read at every start, brought up to date at every end)
- **Next session (state at 2026-12-02 09:50; open item: `APPROACH.md`, stage 2 item 0a, the controller on the code).** Read first: `APPROACH.md`, *Stage 2* (rewritten 2026-12-02, `long-term-plan.md`, *Changes to `APPROACH.md`*); the decoder README's *Item 0, 2026-12-01/02*; findings 520-526.
  - **Owner's decision 2026-12-02 09:50:** the decoder agent is rewritten as proposed: ensemble information gain as curiosity (no bins), stage 1's goal-reaching learner on the code as controller ("as that also works towards goal 1"), the map for goals and subgoals only. The landmark-and-bin agent becomes a check (the *landmark agent*). Its noisy-map questions (520-526) wait until they limit the controller's goals.
  - Where it stands: on noisy screens the landmark rule fails, not only the code (520, 521); five map-side remedies were tried and none holds on tree-10 with paired seeds. Layout-02's sprite screen cannot judge a code or a map change (522); judge on tree-10, 4 paired seeds, at the cheap setting (width 16, batch 32, one gradient step; 523). In clean grid games (NAVIX DoorKey) exact screens as landmarks make the decoder agent as fast as the oracle planner (524).
  - Next, in order (`APPROACH.md`, item 0): (a) the controller on the code: stage 1's learner (`quasimetric-model`, acting by search over its graph) fed φ's codes in place of positions, goals the codes of landmarks; share of goals reached and shortfall against the same learner on true positions, plain and sprite screen, layout-02 and box3. (b) Information gain from an ensemble on the code against counts, on the oracle code first, then the learned one; maze, box3, car, momentum. (c) The whole agent against the landmark agent, tree-10 and box3, paired seeds; its operation count.
  - Live page: `gcrl.long_runs` shows every long command (the owner's rule of 2026-12-02); the page runs from main and restarts itself on merges.

## Waiting for the owner
- DoorKey's gate: the oracle planner needs 5.4-5.9 τ* on 6x6 and 8x8 and never opens the 16x16 door, so by `APPROACH.md`'s rule the game or the gate goes to the owner before a learner is built for it.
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
