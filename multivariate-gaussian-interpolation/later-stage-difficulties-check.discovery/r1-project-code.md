# Later stages' difficulties checked on the learner: options from the own field and the project's code

Lens: goal-conditioned, reward-free RL; exploration; robot learning; game-playing agents; with the project's code and
docs (read 2026-11-28 on `main` at `aeb9bfc`). Options are not ranked or judged.

## Reformulations

Names the problem goes by in fields of this lens, the furthest from the problem first:

- **Software testing: fault injection, mutation testing, metamorphic testing.** Inject one known fault (a difficulty)
  into a system that passes, and see whether the system still passes; or state relations between runs that must
  hold (rotating the maze must not change the score) and test them without an oracle. MDPMORPH applies this to DRL
  agents (https://valerio-terragni.github.io/assets/pdf/li-ase-2025.pdf); the ISSTA 2022 relaxation oracles
  (https://conf.researchr.org/details/issta-2022/issta-2022-technical-papers/34/Metamorphic-Relations-via-Relaxations-An-Approach-to-Obtain-Oracles-for-Action-Polic).
- **NLP behavioural testing: a capability-by-test-type matrix** (CheckList: minimum functionality, invariance and
  directional tests; https://arxiv.org/abs/2005.04118). The "difficulty" is a capability; "alone and together" is a
  row of the matrix with several capabilities.
- **Safety engineering: falsification and adaptive stress testing** (search over the environment for the worlds
  where the agent fails; https://arxiv.org/abs/1812.01647 "Rigorous Agent Evaluation"), and **hazard analysis
  (FMEA)**: a register of each way the system could fail, what causes it, and how it is detected.
- **Comparative cognition: a capability profile from task demands** (Animal-AI Olympics, hidden tests per category,
  https://arxiv.org/abs/1909.07483; Bayesian triangulation / measurement layouts, which infer abilities from tasks
  annotated with how much of each ability they demand, https://arxiv.org/abs/2309.11975).
- **RL: diagnostic benchmark / core-capability suite.** bsuite: small experiments, each isolating one capability
  (exploration, memory, noise, scale, credit assignment) with a scaling knob and a one-page radar report
  (https://arxiv.org/abs/1908.03568, https://github.com/deepmind/bsuite).
- **Robot learning: the real-world RL challenges.** Dulac-Arnold et al. name nine challenges (delays, noise,
  non-stationarity, partial observability, high dimensions, real-time inference, ...) and implement them as switches
  with strengths on DM Control tasks, combinable (realworldrl-suite; https://arxiv.org/abs/1904.12901,
  https://research.google/blog/a-simulation-suite-for-tackling-applied-reinforcement-learning-challenges/).
- **Exploration: stochastic traps and hard-exploration taxonomies** (the noisy TV,
  https://proceedings.mlr.press/v162/mavor-parker22a/mavor-parker22a.pdf; coverage and time in the trap room as the
  diagnostics, https://arxiv.org/pdf/2510.14129).
- **Game agents: generalisation to held-out levels and unsupervised environment design** (Procgen
  https://arxiv.org/abs/1912.01588; MiniHack "scale difficulty by removing simplifying assumptions"
  https://arxiv.org/abs/2109.13202; a generator that seeks worlds the agent fails on).
- **Goal-conditioned RL: a benchmark built to separate capabilities** (OGBench: stitching, long horizons, pixels,
  stochasticity; https://arxiv.org/abs/2410.20092).

Other formulations:

- **Wider:** external validity of a method developed on a narrow distribution: how does one know, early, that what
  works on the development worlds works on the deployment family? (Stage 3's held-back family is this question
  asked once at the end.)
- **Narrower:** does the configuration stage 1 is working with keep its seeing and reaching when each of a fixed
  list of one-change wrappers is put on the stage-1 maze, and on pairs of them?
- **Inverted (what if the need went away?):** it goes away if the learner holds no assumption a later stage can
  break: if it reads nothing from the environment but observations, actions and the reset flag, and nothing in it
  is specific to 2-D positions, continuous actions, or Euclidean observation distance. Then the question becomes an
  audit of the learner's assumptions, not a battery of worlds. It also goes away if early work is done only on worlds
  that already hold every difficulty (no easy worlds to pass with shortcuts).

## What the project already has that bears on it

- One interface for every world, with the learner's side and the scoring side kept apart
  (`packages/gcrl/src/gcrl/environment.py:1-46`, `Environment` at `:64`).
- One-change wrappers that keep starts, goals and moves identical by key: `with_noise` (`environment.py:213`),
  television (`:223`, `:259`), `with_random_step` (`:267`), `with_one_way_door` (`:180`); `own(key)` (`:197`) keeps
  a wrapper's randomness off the inner world's. `VARIANTS` in `config.py:32`; worlds by name in `environment.py:134`.
- Worlds of one difficulty each with exact truth: headwind (`headwind.py`), Dubins and Reeds-Shepp (`car.py`).
- Truth swaps per part: the exact time-to-goal (`time_to_goal.py:119`, `:142`) and the exact step
  (`step_model.py:60`, `:67`), for naming which part fails.
- Rescoring stored networks under other settings on the same evaluation runs, with behaviour counts (cycling, sharp
  turns, leaving after arrival): `checks.rescore` (`checks.py:417`), `checks.behaviour` (`:391`), `checks.acting`
  (`:326`), `checks.check` against the truth (`:158`).
- Reference lines that need no learner truth: the explorer (`explorer.py`) and, planned, the state explorer
  (`PLAN.md:28-37`).
- Sweeps compiled once over many settings and seeds, one record per sweep (`cli.py:114`), records tagged with
  `kind` and `question` and machine time per question (`runs.py:218-236`, `:431`).
- A screening design for on/off levers (`PLAN.md:185`), and layouts sealed until a single run (`PLAN.md:47-49`).
- The learner reads hints from the environment that later stages will not supply in this form: `step_scale`,
  `moves_observation` (`collection.py:263-264`, `:303`, `:312`; `time_to_goal.py:177`, `:205`), Euclidean distance
  between observations over `step_scale` (`graph.py:287`), observation bounds for scaling (`time_to_goal.py:101`,
  `step_model.py:43`), 2-D direction sectors for tries (`collection.py:108`, `:302-307`); the "discrete" action head is a
  grid over the 2-D square (`actions.py:1-5`, `config.py:80`), not a game's own buttons.

## Worked-out options

D1. A catalogue of difficulty wrappers with a strength dial, on the worlds stage 1 already has, combined in pairs by a screening design
    - What: one wrapper per difficulty of goals 1 and 2 that can be expressed on a continuous-control world, in the
      mould of `with_noise` and `with_random_step`: delay between observing and acting, momentum (the action sets an
      acceleration, the observation keeps velocity or not), action repeat / control rate, a world that drifts during
      the run (wind or step length changing slowly), a random linear embedding of the observation into many
      dimensions, observation noise, partial observation (a coordinate hidden), extra useless action dimensions,
      dead zones and saturation of actions, a key-and-door lock, losing (a trap that resets to the start), things that
      move by themselves. Each takes a strength (0 = the plain world), so the check reports the strength at which the
      learner breaks, against the explorer and the plain world (a breaking-point curve, not a pass bit). Pairs and
      triples come from the screening design `PLAN.md` already uses for levers, here applied to difficulties: each
      difficulty's own effect and the pairs that interact, in far fewer runs than every combination.
    - Use: early warning = the catalogue at a fixed strength on `layout-01` to `03` after each confirmed agent; gate =
      the rows marked for this stage and earlier must pass, the rest are reported (R7); after a gate the same
      catalogue at full strength with all rows on (the combined last check of `PLAN.md` *Stage 2*). R2: one wrapper
      per difficulty, so a failure names its cause; interactions are named by the design. R3b: where a wrapper
      breaks the exact cost (momentum, delay), the plain world's cost of the position is used and its excess over a
      reference agent is reported.
    - Source: `environment.py:168-319` (wrappers, `own` keys); `PLAN.md:185` (screening design); realworldrl-suite's
      challenge switches with strengths (https://arxiv.org/abs/1904.12901, https://arxiv.org/abs/2003.11881).
    - Cost: about a session per two or three wrappers (each is 20 to 60 lines plus a test); runs: catalogue of ~12
      wrappers x 2 seeds x 12,000 steps in one compiled sweep per world, roughly the machine time of one question's
      race; pairs by a resolution-IV design add about 16 runs. Wrappers that change the state (momentum, drift)
      cannot reuse the exact `true_steps` and fall back to approximate scoring.

D2. Metamorphic and invariance tests: transformations of the stage-1 worlds to which a general learner must be indifferent
    - What: CheckList's invariance and directional tests applied to the learner. Each test transforms a world it
      already passes so that the truth is known exactly by construction, and checks the score does not change (or
      changes in a known direction): rotate or mirror the maze; rescale units (multiply positions and `step_scale`
      by 7); permute or flip observation coordinates; embed the 2-D position in 64 dimensions by a fixed random
      orthogonal map (later robots' many sensors); remap actions by a rotation or permutation; offer the actions as a
      game's buttons (4 or 18 discrete moves, some useless) through a thin wrapper; hide the hints (`step_scale` set to
      1, `moves_observation` False, bounds wide) — "interface starvation". Directional: adding noise must not raise
      the score; doubling the step must not slow seeing.
    - Use: cheap early warning that names the assumption at fault (R2): a failure under the embedding points at the
      Euclidean landmark distances (`graph.py:287`), one under remapped actions at the 2-D sectors
      (`collection.py:108`). Every truth is the plain world's, exact (R3b not needed). Gate: invariance to the
      transformations that a stage's problems imply must hold.
    - Source: CheckList (https://arxiv.org/abs/2005.04118); MDPMORPH metamorphic testing of DRL agents
      (https://valerio-terragni.github.io/assets/pdf/li-ase-2025.pdf); the project's key-identical variants
      (`environment.py:197`).
    - Cost: each transformation is a wrapper of 10 to 40 lines whose scoring delegates to the inner world; one sweep
      of ~10 transformations x 2 seeds on one layout. Covers difficulties of representation (dimensions, units,
      action form), not of dynamics (momentum, locks, traps).

D3. An assumption and hazard register of the learner: a code audit that maps every assumption to the difficulty that breaks it, before any run
    - What: the inverted formulation. Walk the learner's code and list every place it relies on something a later
      stage removes: hints it reads from the environment (`step_scale`, `moves_observation`, observation bounds), the
      geometry it assumes (Euclidean distance between observations, 2-D action directions, a step model that
      predicts the next observation from a position, a state within one learned step counted as one step away —
      what finding 67 broke on the Dubins car), what it assumes of time (one step per control tick, no delay),
      of determinism and of reversibility. Each row: the assumption, `file:line`, the difficulties that break it
      (from goals 1 and 2, beyond the written stages), the predicted symptom, the cheapest world or wrapper that would
      show it, and its status (unchecked / shown by run X / fixed). An FMEA table.
    - Use: early warning at zero run time, available within a session (R8); tells D1/D2/D4 which worlds to build
      first; R2 by construction (each row names its cause). Updated at each close-out check of *Keeping the tools
      sharp*. Not a pass/fail measurement, so it cannot be a gate by itself (R6 partly).
    - Source: the hints listed above (`collection.py:263-264`, `:303`, `:312`; `graph.py:287`; `time_to_goal.py:177`,
      `:205`; `actions.py:1-5`); finding 67 (`FINDINGS.md`); FMEA as practised in safety engineering; MiniHack's
      "removing simplifying assumptions" (https://arxiv.org/abs/2109.13202).
    - Cost: one to two sessions to write, minutes per question to keep current; no machine time.

D4. A bsuite-style mini-suite: one tiny dedicated world per difficulty, with its own exact truth, scored as a capability profile
    - What: not wrappers on the maze but the smallest world that holds each difficulty, built for it like the
      headwind world and the cars: a double integrator on a line (momentum), a chain with a one-way step back
      (irreversibility), a lever that must be pressed before a door opens (a lock), a room whose lamp says where a
      hidden goal is (partial observation and memory), a pendulum (underactuation), a world with 18 buttons of which 3
      move (a game's controls), a 6-D point among obstacles (dimensions), a trap that resets (losing), a moving
      obstacle (things that move), a noisy TV with a remote (stochastic trap the agent controls), a long corridor of
      repeated rooms (horizon). Each has a scale knob (bsuite's "scaling" axis), an analytic or cheap exact cost, an
      explorer or state explorer as reference, and a one-page radar report over the suite.
    - Use: early warning on the whole goal-1/2 list from stage 1 on, run by rotation or nightly; gate = the worlds
      tagged with this stage or earlier; R2 by construction; "together" needs a second step (D1's pairs or D5).
    - Source: bsuite (https://arxiv.org/abs/1908.03568, https://github.com/deepmind/bsuite; also reimplemented in
      gymnax https://github.com/RobertTLange/gymnax); the project's single-difficulty worlds `headwind.py`, `car.py`
      and the `WORLDS` registry (`environment.py:134`).
    - Cost: each world is a session (the cars took about one, with exact cost); ~12 worlds ~ two to three weeks of
      sessions if built in order of D3's priorities; runs per world are small (low dimensions), one sweep each.

D5. A generator of worlds with difficulty parameters, and a capability profile inferred from many random mixtures
    - What: one procedural generator whose parameters are the difficulties (a maze with momentum m, delay d, noise
      sigma, k locks, a trap, moving things, n observation dimensions, action form ...). Each check draws many short
      worlds with random mixtures, scores the learner on each against a reference agent, and fits a measurement
      model (item response theory, or the Bayesian "measurement layouts" of Animal-AI analysis) in which each world's
      demands are its known parameters: the learner's estimated ability per difficulty and per pair is the answer,
      with uncertainty. One region of the parameter space is held back and used once (stage 3's held-back family,
      brought forward).
    - Use: "alone and together" in one instrument; R2 as the inferred abilities rather than one world per cause;
      R3b: scores against reference lines, not exact truth; R5: the held-back region and the inferred profile are
      read only as warnings.
    - Source: Bayesian triangulation of capabilities (https://arxiv.org/abs/2309.11975); Animal-AI hidden tests
      by category (https://arxiv.org/abs/1909.07483); Procgen's held-out levels (https://arxiv.org/abs/1912.01588);
      the project's sealed layouts (`PLAN.md:47-49`).
    - Cost: the generator is the largest build here (D1's wrappers can be its pieces); many short runs (e.g. 100
      worlds x 3,000 steps), batched by `vmap` only if worlds share a shape; a measurement model of a few hundred
      lines. Attribution is as good as the model's assumptions (the 2023 paper warns category boundaries drive
      conclusions).

D6. An adversarial search over worlds: find the failures nobody listed
    - What: falsification / unsupervised environment design pointed at the learner: an outer search (random search,
      CMA-ES, or a regret-maximising generator like PAIRED) over world parameters and layouts for the worlds where
      the learner falls furthest behind a reference agent (the explorer for seeing, search with true step and time
      for reaching). The found worlds are kept as a regression set; each is then shrunk (delta debugging) to the
      smallest change from the plain maze that still fails, which names its difficulty.
    - Use: the only option aimed at "beyond the written stages" difficulties that are not on any list; early warning
      and last check; not a gate (its worlds change with the learner). R5: the found worlds are read, never trained
      on with settings chosen from them.
    - Source: Rigorous Agent Evaluation (https://arxiv.org/abs/1812.01647); adversarial PCG
      (https://arxiv.org/pdf/2103.04847); adaptive stress testing literature; the project's reference lines
      (`explorer.py`, `checks.acting` at `checks.py:326` for search with truths).
    - Cost: expensive in run time (an outer search of tens to hundreds of learner runs per search), against R4;
      needs a parameterised world space (D1 or D5) to search in; shrinking is a few sessions of tooling.

D7. Existing JAX environment collections as smoke tests, run unchanged through a thin adapter
    - What: an adapter from gymnax / NAVIX (MiniGrid) / Craftax-Classic / XLand-MiniGrid / Jumanji / MuJoCo
      Playground or Brax to the project's `Environment`, filling the learner's side only (observation, actions, reset
      flag) and scoring by what needs no truth: coverage counted from the game's own state (`PLAN.md` *Seeing*: F as
      a list per game), reaching scored against a state explorer or by the mean cost of an approximate cost such as
      the game state's distance. A handful of picked environments covers goal 2's discrete controls and pictures and
      goal 1's robot bodies now, beyond the written stages.
    - Use: early warning of how far the learner is from goal 1 and 2 worlds that nobody designed for it; last check
      after a gate; at a gate, the collection's members are tagged by stage. R2 weak (a game holds several
      difficulties at once); R3b by approximate scores.
    - Source: gymnax (https://github.com/RobertTLange/gymnax), NAVIX (https://arxiv.org/abs/2407.19396), Craftax
      (https://arxiv.org/abs/2402.16801), Jumanji (https://arxiv.org/abs/2306.09884), the adapter libraries Stoa
      and Jaxnasium (https://github.com/adzcai/Stoa, https://arxiv.org/pdf/2610.36075); the planned stage-2 small
      games and stage-3 collection (`long-term-plan.md` *Stage 3*).
    - Cost: an adapter per library (one to two sessions each); the learner's hints (`step_scale`,
      `moves_observation`, 2-D sectors) must be given values or the learner fails at once, which is itself a finding
      (see D3). Picture observations exceed the reference budget early (`PLAN.md` *What would change the plan*).

D8. Offline component probes: no training runs, only stored networks and recorded experience from difficulty worlds
    - What: the cheapest-question-first rule applied to the check. Two kinds: (a) `checks.rescore` extended to take a
      world wrapper as a variant, so a stored network is evaluated under delay, noise, embedding or remapped actions
      on the same evaluation runs (acting robustness, no learning); (b) each learned part (time-to-goal, step model,
      graph, early tries) fitted on fixed experience recorded by the explorer or a random walk in a difficulty
      world, and checked against that world's truth or approximate truth with `checks.check` and the gap sign
      (`checks.py:143`). The truth swaps (`time_to_goal` "exact", exact step) localise a failure to a part.
    - Use: early warning in minutes of machine time per difficulty (R4, R8); R2 at the level of the learner's parts,
      finer than the difficulty; misses failures that only show while exploring and learning together (e.g. finding
      65's corridor), so it cannot be the gate on its own.
    - Source: `checks.py:158` (`check`), `:326` (`acting`), `:417` (`rescore`), `:143` (`gap`); the truth swaps
      (`time_to_goal.py:119`, `step_model.py:60`; README *Stage 1, question 1*); `PLAN.md` *How the search is run*
      ("a test on fixed recorded experience before a full run").
    - Cost: rescore under a wrapper is a small change to `checks.rescore` (it builds the world from the record at
      `checks.py:438`); fitting parts offline needs a recorder for explorer experience in any world and a fit loop
      reusing the learner's losses, a few sessions.

## Other titles

- The owner's proposal: one world that holds every difficulty at once, run as a last check.
- A continuous "shadow" run: every sweep in the queue also runs one short member on a rotating difficulty world.
- The learner's own signs of working (gap, bound breaks, model error from unseen starts) watched on difficulty worlds in place of outside scores.
- Pre-registered predictions per difficulty before each check, with surprises as the warning.
- A sealed hold-out of difficulty worlds whose results only a summary reveals, so settings cannot be tuned on them.
- A path of small steps from the maze towards each later stage (maze, maze with momentum, with delay, ...), reporting the first step that breaks: a distance to failure.
- Scores normalised by reference agents (explorer, random, search with truths) per world instead of by exact truth.
- A tiny stage-2 game (keys, doors, buttons) built now in the same interface as an early discrete-controls check.
- A real-time and budget probe: the same configuration at the lower budget levels and with a step-time limit, as stage 4's early warning.
- A table of MDP properties (reversibility, stochasticity, observability, order of the dynamics, action form, horizon) with an argument per learner part of which properties it needs.
- Robot bodies from MuJoCo Playground run with a coarse cost (distance of a body point) as goal 1's smoke test.
- An Atari-like small screen game set (MinAtar in gymnax) for goal 2's discrete controls and pictures.
- Cross-checking against an established learner (stage 3's competitors brought forward) on the same difficulty worlds: where the competitor passes and ours fails, the difficulty is ours.
- Mutation testing of the learner instead of the world: switch off one part at a time on each difficulty world to see which parts each world actually exercises (a world that passes with a part removed tests nothing of it).
- A coverage map of difficulties by finding: each finding in `FINDINGS.md` tagged with the difficulties its worlds held, showing which difficulties have no evidence.
