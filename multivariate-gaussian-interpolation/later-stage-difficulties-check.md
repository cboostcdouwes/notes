# Later stages' difficulties, checked on the learner

## Problem
Confirmed by the user: 2026-11-28
From stage 1 on, the owner needs to know which difficulties that goals 1 and 2 can bring (any robot, any
single-player game, beyond the written stages) the present learner handles, alone and together, so that early work
does not build on assumptions a later stage breaks. The answer serves as an early warning now, a last check after a
gate, and part of each gate, where the difficulties of that stage and earlier must pass and later ones are only
reported. Approximate scores are acceptable where exact truth is too expensive; naming which difficulty caused a
failure is valued, not required.

## Situation
- Stage 1 is the open stage; stage 0 was declared ready on 2026-11-25. Read: `TODO.md`, *Session state*.
- Stage 1's problems: the maze (layouts 01 to 20), four variants (noise everywhere, noise in one room, a random part
  in every step, a one-way door on a loop), the headwind world, and the Dubins and Reeds-Shepp cars. Read:
  `PLAN.md`, *Stage 0* step 10 and *Stage 1*; `gcrl/environment.py:134` (`WORLDS`).
- The variants are wrappers on an environment (`with_noise`, `with_random_step`, `with_one_way_door`), each adding one
  change. Read: `gcrl/environment.py:168-275`.
- Every environment meets one interface: the step and the observation, and for scoring only the cost, the best step,
  the reach and F. Read: `PLAN.md`, *Stage 0* step 3; `gcrl/environment.py` docstring.
- Stage 2 (the maze as a picture, eight small games with one difficulty each, discrete controls) is planned in
  `PLAN.md`; none of it is built. Read: `PLAN.md`, *Stage 2*; package listing, 2026-11-28.
- Stages 3 (noise, momentum, delay, a changing world, more dimensions, small simulated robots, a game collection, a
  held-back family) and 4 (real time on the robot's computer, for days) are in the notes only; `PLAN.md` plans up to
  stage 2 ("What lies further along the goals is not planned here"). Read: `long-term-plan.md`, *Stage 3*,
  *Stage 4*; `PLAN.md` line 5.
- The owner decided on 2026-11-28 that after stage 2's gate "one world that combines the difficulties of both stages
  is run once with that configuration, as a last check of how they act together. It is not a gate." Proposed by
  Claude in answer to the owner's question whether such a world would be useful. Read: `PLAN.md`, *Stage 2*;
  `long-term-plan.md`, 2026-11-28.
- A world of one difficulty already exposed a flaw that the maze could not: on the Dubins car the learner rates a
  pose within a step of the goal but beside or behind it as arrived (finding 67, open). Read: `FINDINGS.md:76`.
- No agent yet works on the cars: Dubins J stays at 0.48 to 0.49 within 12,000 steps (finding 66). Read:
  `FINDINGS.md:75`.
- What started this research: the owner asked whether the Dubins car models problems of later stages, then whether
  an agent that works on it would also work with momentum, then for "an environment that models all problems the
  future gates might require to be solved", and after Claude's list of 22 problems and its advice to use such a
  world only as a last check, "Run the research". User, 2026-11-28 (this conversation).
- Run time is to be spent on new ideas, not on verification (rule of 2026-11-24). Read: notes `CLAUDE.md`.
- Gates are met with one configuration across a stage's problems. Read: `PLAN.md`, *Stage 2* gate; `GOALS.md`.
- What is wrong: the owner worries that stage 1's worlds let the learner pass with methods that will not survive
  later stages. User, 2026-11-28 (chosen option "Worried stage 1 misleads").
- What the check is for: an early warning during the present work, a last check after a gate, and a gate. User,
  2026-11-28 (three options chosen; "Something to improve on" not chosen).
- Scope: every difficulty goals 1 and 2 could bring, beyond the written stages. User, 2026-11-28 (chosen option
  "Everything for goals 1–2").
- A gate is defined in `PLAN.md`, which changes only with the owner's word; a gate holding this check would be such a
  change. Read: notes `CLAUDE.md`.
- A gate demands that the difficulties of its stage and earlier pass; later ones are only reported. User,
  2026-11-28 ("Pass what's done so far").
- Build effort is not a requirement: offered as a value and not chosen. User, 2026-11-28 (was R9, a won't; moved here
  after the round-3 bias check).
- Round 1 answers: stand-ins are enough; covered means a growing list with plausible pairs, all on at the last
  check; "no tuning" forbids only picking numeric settings to pass a probe; pass levels by one rule; the gate use's
  need is that a stage is not declared done while it relies on something its own or earlier difficulties break; no
  spike before the decision is reviewed. User, 2026-11-28.
- Time horizon: the first early warning is needed before stage 1's gate, built alongside stage 1's questions. User,
  2026-11-28.
- Values beyond the need: little run time, and no tuning of the learner on the check. Build effort was not chosen.
  User, 2026-11-28.

## Related decisions
Parts of this decision, kept in this log for now since they are scored together: (1) the catalogue of difficulties (what is on it, how it grows); (2) the form of the check; (3) how a gate reads it, a change to `PLAN.md` that is the owner's. (3) becomes its own proposal once (1) and (2) are decided.

## Requirements
| # | Requirement | Reason (what breaks without it) | Source | Priority | Verified |
|---|---|---|---|---|---|
| R1c | Every difficulty on a catalogue can be checked on the learner, alone and in plausible pairs, with all on together at the last check; the catalogue covers robots of any kind and any single-player game and grows whenever a finding or a plan names a difficulty no row holds | Stage 1's worlds may let the learner pass with methods that do not survive later stages; an open-ended list needs a rule for what counts as covered | user, 2026-11-28, round 1 ("Growing list + pairs"); replaces R1b | must | yes |
| R6b | The check serves as an early warning during the present work, as a last check after a gate, and keeps a stage from being declared done while it relies on something its own or earlier difficulties break | The owner's chosen uses; the gate use's need as the owner confirmed it | user, 2026-11-28, round 1 follow-up ("Yes, that's the need"); replaces R6 | must | yes |
| R7 | At a stage's gate, the difficulties of that stage and earlier must pass; later ones are only reported | During stage 1 the learner will fail most later difficulties; a gate demanding them could never be met | user, 2026-11-28 ("Pass what's done so far") | must | yes |
| R2 | A failure can be traced to the difficulty that caused it | Valued for acting on an early warning; a plain pass or fail still helps | user, 2026-11-28 ("Should") | should | yes |
| R3b | Scores may rest on an approximate truth where an exact one is too expensive | The owner accepts it; exact truth for momentum, objects or pictures is a costly search | user, 2026-11-28 ("Approximate is fine"); replaces R3 | could | yes |
| R4 | Checking costs little run time compared with trying new ideas | Rule of 2026-11-24 on spending run time; the owner chose it again | notes `CLAUDE.md`; user, 2026-11-28 ("Little run time") | should | yes |
| R5b | Numeric settings of the learner are never picked to pass a probe; changes of design after an early warning are allowed | Early warnings exist to steer the design; settings fitted to the probes would show nothing about what the learner was not fitted to | user, 2026-11-28, round 1 ("Only setting numbers"); replaces R5 | must | yes |
| R10 | A difficulty may be checked on a stand-in world that holds it (a wrapper on the maze), not only on a world of its own kind | The owner accepts stand-ins for every use | user, 2026-11-28, round 1 ("Stand-ins are enough") | could | yes |
| R11c | A row passes at a gate when the learner, learning there from scratch, keeps its score within one fixed share of its score on the same world without the difficulty; where it already fails that plain world, it must instead score clearly better than a crippled learner lacking the capability the row tests. One rule for every row | Every row can be gated, including difficulties no part of the learner addresses; the plain world says nothing where the learner already fails it (the cars) | user, 2026-11-28, round 3 ("Plain-world drop"); replaces R11b | must | yes |
| R12 | "Handles" means the learner learns the difficulty from scratch, online, in a world holding it, in the stage's condition; carrying over from stage 1 does not count | A carried-over agent "can probably handle fewer situations" | user, 2026-11-28, round 2 | must | yes |
| R13 | Each probe is shown able to fail: a crippled learner scores below the row's pass level | A probe that cannot fail is no check; wanted, not required | user, 2026-11-28, round 2 ("Should") | should | yes |
| R14b | A row is reported, never gated, while R11c cannot be applied to it: the learner fails its plain world and it has no crippled learner yet | R11c's base is missing for it | user, 2026-11-28, round 2 follow-up ("Report only"), narrowed by R11c; replaces R14 | must | yes |
| R15 | Rows no written stage holds are gated at the last gate of the goals; before that they are reported | They have no stage of their own | user, 2026-11-28, round 2 follow-up ("Last stage's gate") | must | yes |
| R4b | Each pass of the check runs within a fixed budget, spent first on the rows that matter most (how likely they break the learner, how costly finding out late is, how costly the probe is) | Every probe is a run from scratch (R12); run time goes to new ideas | user, 2026-11-28, round 2 follow-up (chose O12, "Risk-ranked"); refines R4, whose need it serves | should | yes |
| R8 | A first early warning exists before stage 1's gate | The owner's time horizon; a warning after the gate cannot steer stage 1's work | user, 2026-11-28 ("Before stage 1's gate") | must | yes |

## Options
| # | Summary | Fits | Costs | Reversibility | Verdict |
|---|---|---|---|---|---|
| O1 | The owner's proposal: one environment that holds every problem the future gates might require (the 22 listed in this conversation) | Together: every difficulty in one run, as the owner asked; a last check of interaction | No result per difficulty or per stage; the largest build (picture, arm, momentum, locks, real time in one world); truth only approximate | cheap (a world, no format) | not applicable (R1c, R7, R11b, must) |
| A1 | Behaviour-suite of one-difficulty probes: one tiny world per difficulty, each with a scaling knob, run at fixed step budgets, auto-summarised into a capability  | One result per difficulty (R2, R7); the field's documented pattern (bsuite) | Nothing about difficulties together; tiny worlds are stand-ins | cheap | trailing (R1c); part of O4 |
| A2 | Composable perturbation wrappers on any base world, combined factorially or by pairwise covering, with per-wrapper severity. | Difficulties alone and in pairs on worlds that exist (RWRL suite pattern) | Wrappers on a 2-D maze are stand-ins for an arm or a game; no protection against tuning | cheap | trailing (R1c, as D1); part of O4 |
| A3 | A world-description language with competency tags: worlds written or sampled from rules, level files or a grammar, each tagged with the difficulties it needs, w | Worlds written in a description language, tagged per difficulty; held-out combinations | A language and its interpreter to build; truth per world from a generic planner | costly (worlds written in the language) | trailing (R8, R4); part of O5 |
| A4 | An open-ended 2D physics sandbox that procedurally generates continuous and discrete tasks and bodies, sampled per difficulty and held out per stage. | Real variety of bodies and tasks (Kinetix, JAX, MIT per an aggregator, unverified) | Episodic, reward-based: conversion to reset-free goal reaching with coverage; no per-difficulty switch | cheap | trailing (R2, R7, R8) |
| A5 | Adversarial failure search: a regret- or stress-testing search over difficulty parameters that returns the worlds (and combinations) where the learner fails. | Finds failures nobody listed | Tens to hundreds of learner runs per search; no stable stage-tagged set | cheap | trailing (R4, R7); part of O6 |
| A6 | Federation of existing external suites: one adapter per external benchmark, each mapped to the difficulties it represents, with a held-out split never looked at | Real games and robots, a held-out split (OGBench, Craftax, ALE, DMC) | One adapter per suite to reset-free goal reaching; difficulties mixed within each world | cheap | trailing (R2, R4, R8) |
| A7 | Capability profile by measurement layout or item response theory, with a distilled cheap subset for routine runs. | A per-difficulty ability with uncertainty from mixed worlds | Needs a source of worlds; many runs to fit | cheap | trailing (R1b, R4); part of O5 |
| A8 | Worlds written on request by a foundation model or a generative world model from a difficulty description. | Worlds from a description, open-ended | Truth and correctness of each world unknown; needs a model at hand | cheap | trailing (R3b, R8, R2) |
| B1 | Difficulty feature model plus t-way covering arrays: every difficulty becomes a composable world modifier, and an ACTS-generated array runs every pair (or tripl | Every pair (or triple) of difficulties in few runs; interactions named | Needs each difficulty as a switch; no protection against tuning | cheap | trailing (R1c: a design, no worlds of its own); part of O4 |
| B2 | SOTIF-style ODD and triggering-condition catalogue: a living scenario library sorted into known-safe, known-unsafe, unknown-unsafe and unknown-safe, with each s | A living catalogue: known and unknown difficulties sorted, gates as a declared domain | A process, runs nothing by itself | cheap | trailing (R1b, R6); part of O4 |
| B3 | Falsification search over world parameters: an adaptive stress tester (cross-entropy or MCTS) searches the continuous difficulty space for the mildest combinati | The mildest failing combination in a continuous difficulty space | Many learner runs; result changes with the learner, so no stable gate set | cheap | trailing (R4, R7); part of O6 |
| B4 | Shrink and localize failures: delta debugging and adaptive FIC identification turn a failing combined world into the smallest set of difficulties that still fai | Turns a failing combined world into its smallest failing set of difficulties (R2) | Needs switches; several runs per failure | cheap | trailing (R1b, R7); part of O4 and O6 |
| B5 | Mutation testing of the check: build deliberately flawed "shortcut learners", each relying on one assumption a later stage breaks, and require that the check fl | Shows each probe detects the assumption it claims to | Checks the check, not the learner | cheap | not applicable (R1b, must); part of O4 |
| B6 | Sealed holdout worlds behind a Ladder-style gate: the check's concrete worlds and seeds stay hidden from development, and only a rate-limited, thresholded verdi | Keeps the gate's worlds unseen, so the gate stays honest (R5) | Provides no worlds itself; a seal broken once is broken | one-way (once seen, a sealed instance is spent) | not applicable (R1c, must); no longer part of O4 (R5b) |
| B7 | Metamorphic relations as approximate oracles: score the learner on pairs of worlds that must give the same or a predictably shifted result, so no exact optimal  | Scores without exact truth by pairs of worlds that must score alike | Needs paired runs; covers only difficulties expressible as a transformation | cheap | trailing (R1c); part of O4 |
| B8 | Target-in-the-loop tier (the X-in-the-loop ladder): from stage 1 on, a small fixed set of real targets runs as the top test tier, each with its own interface an | Real targets with difficulties nobody listed | No physical robot exists (GOALS.md); real games need adapters; slow; no tracing | cheap | trailing (R2, R4, R8) |
| C1 | Difficulty equivalency clustering: rate the open list of robot and game difficulties on a few shared characteristics, group them, and check one rotating represe | Fewer probes: one rotating representative per group of alike difficulties | Grouping is a judgement; a group's members can fail differently | cheap | trailing (R1b, R2); a variant of O4 for R4 |
| C2 | Q-matrix diagnosis: tag each check world with the difficulties it holds and fit a mastery profile per difficulty, so that failures in mixed worlds are attribute | Attributes failures in mixed worlds to difficulties (R2) | A fitted model; needs many mixed runs | cheap | trailing (R1b, R4); part of O5 |
| C3 | Generative world templates with sealed forms: each difficulty is a template whose "radicals" (the difficulty's dials) and "incidentals" (layout, seed, scale, ap | Fresh, sealed instances drawn from templates for each gate (R5) | Each probe written as a template with dials | cheap | trailing (R4); no longer part of O4 (R5b) |
| C4 | Break-point titration: for each difficulty dial, search for the intensity at which the learner stops reaching goals (the "maximum tolerated dose") and track tha | A margin per difficulty instead of pass/fail; tracks drift between learner versions | A search per dial: several runs each | cheap | trailing (R4); option within O4 |
| C5 | Fractional-factorial screening of combinations: treat each difficulty as an on/off factor and run a resolution-IV or resolution-V fraction of all combinations,  | Main effects and pairs of on/off difficulties in a fraction of the runs | Higher-order interactions aliased | cheap | trailing (R1c: a design, no worlds of its own); part of O4 |
| C6 | Shortcut controls and provocation worlds: for each stage-1 pass, run a control world that removes the cue the stage-1 solution might depend on. Also run a provo | A control world that removes the cue a stage-1 solution may lean on, and a world loading the latent weakness | Needs the cue named per solution | cheap | trailing (R1c); part of O4 |
| C7 | Graded prompting: when the learner fails a difficulty, give it a ladder of help and record how much help it needed to succeed. The level of help, not the failur | How much help the learner needs per difficulty | Help is a change to the learner or world per difficulty; more runs | cheap | trailing (R1b, R6, R4) |
| C8 | Embedded threat audit: scatter difficulty events into the learner's ordinary training worlds and score from the logs how it handled each one, so no separate che | No separate runs: difficulty events inside training worlds | The learner's settings are then chosen on worlds holding the difficulties | cheap | trailing (R2, R7, R8) |
| E1 | Derived property catalogue: compute each world's decision-process properties analytically and map failures as regions in that property space | A catalogue derived from properties (controllability, observability, reversibility, ...), reaching beyond written lists | Computing properties for a learned or picture world is hard; runs nothing | cheap | trailing (R6, R7); a way to grow O4's catalogue |
| E2 | Dial wrappers with covering arrays and step-stress limits (materials testing / HALT) | Dial wrappers, covering arrays, step stress to breaking | Same as D1 | cheap | trailing (R1c, as D1); part of O4 |
| E3 | Falsification / reverse stress test: an optimiser searches a parameterised world generator for the smallest world the learner fails | Smallest failing world from a generator, a planner keeps it solvable | Same as B3, plus the generator | cheap | trailing (R4, R7); part of O6 |
| E4 | Open-ended failure archive: a POET-style generator grows a diverse catalogue of worlds that break the learner, so the catalogue is derived rather than listed | A growing archive of worlds the learner fails, catalogue derived not listed | The heaviest run time; no stable stage set; slow to start | cheap | trailing (R4, R7, R8) |
| E5 | Assumption ledger with runtime monitors: the learner states the assumptions each component relies on and checks them online in every world | Components declare assumptions; monitors flag violations online in any world | Monitors to build per assumption; a monitor flags, it does not score | cheap | trailing (R1b, R6) |
| E6 | Metamorphic relations: world transformations under which the score should stay the same (or change in a known direction), so no exact truth is needed | Invariance under relabelling, rescaling, pixels, extra dimensions | Same as B7 | cheap | trailing (R1c); part of O4 |
| E7 | Knockout reference panel: deliberately crippled learners, each missing one capability, validate that every check world tests what it claims and diagnose failure | Crippled reference learners validate each probe and diagnose by pattern | Same as B5 | cheap | not applicable (R1b, must); part of O4 |
| E8 | Capability profile by Bayesian measurement layout: infer an ability level per difficulty from many cheap mixed worlds, each annotated with its demands | Per-difficulty ability by a Bayesian measurement layout; picks the next world | Same as A7 | cheap | trailing (R1b, R4); part of O5 |
| D1 | A catalogue of difficulty wrappers with a strength dial, on the worlds stage 1 already has, combined in pairs by a screening design | Wrappers with a strength on worlds that exist; pairs by screening; breaking strength | No sealing; stand-ins for real bodies | cheap | trailing (R1c: no catalogue rule, rows only where a maze wrapper fits); part of O4 |
| D2 | Metamorphic and invariance tests: transformations of the stage-1 worlds to which a general learner must be indifferent | Exact truth kept; a failure names the assumption; includes withholding the environment's hints | Covers only what a transformation expresses | cheap | trailing (R1c); part of O4 |
| D3 | An assumption and hazard register of the learner: a code audit that maps every assumption to the difficulty that breaks it, before any run | Zero run time; exists within a session; names the assumption a later difficulty breaks (would have named finding 67 before the car runs). Variant: kept as a review step for every idea taken into the learner | Says what may fail, not whether the learner handles it | cheap | not applicable (R1b, must); part of O4 |
| D4 | A bsuite-style mini-suite: one tiny dedicated world per difficulty, with its own exact truth, scored as a capability profile | One tiny world per difficulty with its own exact truth | Building each world; nothing about combinations | cheap | trailing (R1c); part of O4 |
| D5 | A generator of worlds with difficulty parameters, and a capability profile inferred from many random mixtures | A generator with difficulty parameters; profile from random mixtures; a held-back region | The generator is the build; many runs | costly (worlds defined by the generator) | trailing (R4, R8); part of O5 |
| D6 | An adversarial search over worlds: find the failures nobody listed | Failures nobody listed, shrunk to the smallest change from the plain maze | Same as B3 | cheap | trailing (R4, R7); part of O6 |
| D7 | Existing JAX environment collections as smoke tests, run unchanged through a thin adapter | Existing JAX collections run unchanged (gymnax, Craftax, XLand-MiniGrid, Jumanji, MuJoCo Playground) | Same as A6 | cheap | trailing (R2, R4); variant of A6 |
| D8 | Offline component probes: no training runs, only stored networks and recorded experience from difficulty worlds | No training runs: stored networks and recorded experience from difficulty worlds; truth swaps name the part | Says which part fails on given data, not whether the learner handles the world | cheap | trailing (R1b, R6, R7) |
| O2 | Do nothing / follow the plan as written: the combined world once after stage 2's gate; stage 3's problems as the notes plan them | Costs nothing now | No warning before stage 2's gate; stages 3 and 4 not in `PLAN.md` | cheap | not applicable (R8, R1b, must) |
| O3 | The simplest thing: run the present best agent on stage 1's worlds with the environment's hints withheld (`step_scale`, `moves_observation`, bounds learned from data), against the same agent with them | One run pair; exact truth; names the hints the learner leans on | One difficulty (K23 of the draft) only | cheap | trailing (R1b, R6); part of O4 |
| O4 | Claude's synthesis, a ladder (round 3: probes are runs from scratch (R12); runs per pass ranked by risk (O12, R4b); gate rows need a knockout (R11b, R14); unstaged rows gated at the last gate (R15)): (1) an assumption register of the learner (D3), now; (2) a catalogue of difficulties that grows by a rule (B2; E1 to derive new rows); (3) one probe per row with a strength: a wrapper on a world that exists (D1/A2/E2), a tiny world where no wrapper fits (D4/A1), an invariance pair where it is a transformation (D2/E6/B7; O3 is one); (4) each probe shown to catch a knockout learner that lacks the capability (B5/E7); (5) rows tagged by stage, so a gate reads its own and earlier rows (R7); (6) pairs by a screening design (B1/C5), and at the last check every switch on (O1's best variant), shrunk to its cause on failure (B4) (a sealed set (C3/B6) dropped in round 2: R5b allows design changes after a warning and forbids only picking numbers); the interface widened so that a game's buttons and a picture can be rows (O8) | R2 ✓ (one switch per difficulty, shrinking for combinations); R7 ✓ (stage tags); R6 ✓ (fixed strength for the warning, gate rows, all-on last check); R8 ✓ (wrappers on existing worlds take a session per two or three). R13 ✓ (knockouts show a probe can fail). Gains no requirement covers, tie-breakers only: tiny worlds for rows no wrapper fits; the register as the first warning before any run | Build (corrected after the bias check): `with_noise` and `with_random_step` take any environment and nest; only `with_one_way_door` needs the maze's parameters, and the one-at-a-time, maze-only limit is in `variant_from_params` and `world()` (`environment.py:137-165`); wrappers keep the scoring truth (`cost`, `best_cost`) and drop only the truth swaps `true_steps`/`true_step` (`:188`, `:249`, `:272`) (corrected in round 2); momentum and delay need new state and their own cost; discrete controls and pictures cannot be wrappers under the present interface (actions are points of the unit ball, `environment.py:7-17`) and need the interface widened; stand-ins on a 2-D point maze carry stage 1's own structure; runs: one sweep per pass | cheap (tooling) | leading |
| O5 | Claude's synthesis, generator and profile: a world generator with difficulty parameters (D5/A3), many short random mixtures, a per-difficulty ability fitted by a measurement model (C2/E8/A7), a held-back region of the parameters for gates (C3) | Combinations sampled widely, higher-order ones included; ability with uncertainty per difficulty | The generator is the build; many runs per profile; tracing through a model | costly (worlds defined by the generator) | runner-up |
| O6 | Claude's synthesis, search first: adversarial or falsification search over a parameterised world space (A5/B3/D6/E3), each failure shrunk to its cause (B4), found worlds frozen per stage | Finds what no list holds (R1b's "beyond the written stages") | Tens to hundreds of runs per search; the found set changes with the learner, so a gate needs a frozen subset | cheap | trailing (R4) |
| O7 | From the bias check: build stage 2's eight one-difficulty games now (`PLAN.md` *Stage 2*: Far, Locked, No way back, Others, Partial view, Repeating, Skill, Noise), with state observations first | Defined, stage-tagged and gated by the plan already; one difficulty each | Discrete controls: the learner has no form for a game's buttons yet (A7 of the draft); stage 2 only | costly (eight games and a discrete-action form for the learner) | trailing (R1c); part of O4 (its stage-2 rows) |
| O8 | From the bias check: a contract audit of the environment interface: for each difficulty, which field it cannot supply (unit-ball actions, bounds, `step_scale`, `moves_observation`, reach, F), with a stub environment per difficulty fed to the learner for a few steps | Zero run time to speak of; shows where the interface itself is a stage-1 assumption | Says what cannot run, not what the learner handles | cheap | trailing (R1b, R6); part of O4 (step 1) |
| O9 | From the bias check: widen stage 1's own gate with one or two cheap worlds of later difficulties | Attacks "stage 1 misleads" directly | As must-pass rows it demands later difficulties at stage 1's gate | costly (a `PLAN.md` gate) | not applicable (R7, must) |
| O10 | From the bias check: a review of the method class against known theory (e.g. learned temporal distances optimistic under random dynamics) | No runs; names failure modes the code audit cannot see | Says what may fail | cheap | trailing (R1b); part of O4 (step 1) |
| O11 | The owner's proposal in its best form: one combined world whose difficulties are switches, all on for the last check, any subset on for tracing | Keeps the owner's "together"; switches give "alone" and tracing | Needs composable wrappers (the present ones are maze-only and pick one at a time) and a truth per combination | cheap | trailing (tie with O4's step 6, of which it is the core); part of O4 |
| O12 | From the round-2 bias check: a risk-ranked catalogue: rows ranked by likelihood x harm of finding out late x probe cost; runs spent top-down | Meets R4 inside O4 | A ranking is a judgement | cheap | chosen by the owner as O4\'s way to meet R4 (R4b); trailing alone (R1c) |
| O13 | From the round-2 bias check: rotating probes: each confirmed agent runs a few rows, coverage builds over time | Almost no extra run time | A row's warning waits for its turn | cheap | trailing (R4b: the owner chose ranking over rotation) |
| O14 | From the round-2 bias check: short-budget proxy probes: a part's error against the truth early in a run instead of J at the end | Short runs | Only where a truth swap exists; a proxy is not J | cheap | trailing (R1c: proxies need a truth swap, and every wrapper drops it); compatible with O4 to shorten runs |
| O15 | From the round-2 bias check: transfer only: agents trained on stage 1's worlds scored on the probe worlds, no new training | Cheapest | Answers carrying over, not learning there | cheap | not applicable (R12, must) |
| O16 | From the round-3 bias check: pass level = the drop from the plain world, where the learner succeeds on the plain world; a knockout only where it does not | Gates rows whose difficulty no part of the learner addresses (noise, delay, partial view, a changing world, buttons: no matching switch in `config.py:60-129`); says how much the difficulty costs, not only that a part is used | Needs the owner to replace R11b | cheap | chosen by the owner as R11c; part of O4 |
| O17 | From the round-3 bias check: an upper anchor: the learner against its own truth-swapped version on the same probe; the gap names the failing part | R2 by part | Wrappers must keep `true_step`/`true_steps` | cheap | trailing (R11b); compatible with O4 as a diagnostic |
| O18 | From the round-3 bias check: a first catalogue from what exists: the cars, headwind and the maze variants tagged as rows, findings 66, 67, 68 and 70 as their first results; no build | A first early warning now (R8) | Only the difficulties stage 1 already holds | cheap | part of O4 (its first rows) |
| O19 | From the round-3 bias check: the register predicts each probe's result before it runs; each run also scores the register | The cheap analysis earns trust or loses it, row by row | Predictions written per probe | cheap | part of O4 (step 1) |

## Design-space map
Axes: what the check is made of (analysis of the learner / worlds built here / external worlds / generated worlds) x who picks the cases (listed / derived / sampled / searched) x when it runs (before any run / each confirmed agent / gates / once).

| | listed | derived | sampled | searched |
|---|---|---|---|---|
| analysis | D3, O3 (as a question), B2 | E1, E5 | — | — (a proof search over the learner's code: not sensible at this size) |
| built here | O1, A1, A2, B1, C5, D1, D2, D4, E2, E6, B7, C6, C7, O3, O4 | E1 (worlds from properties) | C3, C1 | A5, B3, D6, E3, B4 |
| external | A6, D7, B8 | — | A4 (Kinetix levels) | A4 with A5 (search over Kinetix levels) |
| generated | A3, A8 | — | D5, A7, C2, E8, O5 | E4, O6 |

Empty cells: analysis x sampled has no sensible option; external x derived would need each external world's properties computed, the same as E1 on an external world. No further generator was run for them.

## Matrix
Scored alone; a composite (O4, O5, O6) is scored as a whole. R3b and R10 are permissions: ✓ unless an option needs what they do not allow. Rescored in round 2 for R1c, R5b, R6b, R10, R11; in round 3 for R11b (a knockout as base) and R12 (learning from scratch), with R13, R14, R15 and R4b added after the round-3 rejection check (R13 ~: a knockout could be added; R14, R15 ✓ where rows exist to apply the rule to; R4b ~: ranking could be adopted).

| Option | R1c | R6b | R7 | R2 | R3b | R4 | R5b | R8 | R10 | R11b | R12 | R13 | R14 | R15 | R4b | ✗ or ~ |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| *priority, verified* | must, yes | must, yes | must, yes | should, yes | could, yes | should, yes | must, yes | must, yes | could, yes | must, yes | must, yes | should, yes | must, yes | must, yes | should, yes | |
| O4 | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ R4 |
| O5 | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R2, ~ R4, ~ R13, ~ R4b |
| O6 | ~ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ✗ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| O3 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R13, ~ R4b |
| O1 | ✗ | ~ | ✗ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ✓ | ✗ | ~ | ~ | ~ | ✗ R1c, ~ R6b, ✗ R7, ✗ R2, ~ R4, ~ R8, ✗ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| O2 | ✗ | ✗ | ~ | ✗ | ✓ | ✓ | ✓ | ✗ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ✗ R1c, ✗ R6b, ~ R7, ✗ R2, ✗ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| A1 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| A2 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| A3 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R8, ~ R13, ~ R4b |
| A4 | ~ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R2, ~ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| A5 | ~ | ~ | ~ | ~ | ✓ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ✗ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| A6 | ~ | ~ | ~ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ~ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| A7 | ~ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R4, ~ R8, ~ R13, ~ R4b |
| A8 | ~ | ~ | ~ | ~ | ~ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ~ R3b, ~ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| B1 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| B2 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| B3 | ~ | ~ | ~ | ~ | ✓ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ✗ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| B4 | ~ | ~ | ~ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R4, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| B5 | ✗ | ~ | ~ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ~ | ✓ | ~ | ~ | ~ | ✗ R1c, ~ R6b, ~ R7, ~ R4, ~ R11b, ~ R12, ~ R14, ~ R15, ~ R4b |
| B6 | ✗ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ✗ R1c, ~ R6b, ~ R2, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| B7 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| B8 | ~ | ~ | ~ | ✗ | ✓ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ✗ R2, ✗ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| C1 | ~ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R2, ~ R13, ~ R4b |
| C2 | ~ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R4, ~ R8, ~ R13, ~ R4b |
| C3 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R8, ~ R11b, ~ R13, ~ R4b |
| C4 | ~ | ~ | ✓ | ✓ | ✓ | ✗ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ✗ R4, ~ R13, ~ R4b |
| C5 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| C6 | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R7, ~ R13, ~ R4b |
| C7 | ~ | ~ | ~ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R4, ~ R11b, ~ R13, ~ R4b |
| C8 | ~ | ~ | ~ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| E1 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R8, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| E2 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| E3 | ~ | ~ | ~ | ~ | ✓ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ✗ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| E4 | ~ | ~ | ~ | ~ | ✓ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ✗ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| E5 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R8, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| E6 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| E7 | ✗ | ~ | ~ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ | ~ | ✗ R1c, ~ R6b, ~ R7, ~ R4, ~ R11b, ~ R14, ~ R15, ~ R4b |
| E8 | ~ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R4, ~ R8, ~ R13, ~ R4b |
| D1 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| D2 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| D3 | ✗ | ~ | ✗ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ✗ R1c, ~ R6b, ✗ R7, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| D4 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| D5 | ~ | ✓ | ✓ | ~ | ✓ | ✗ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R2, ✗ R4, ~ R8, ~ R13, ~ R4b |
| D6 | ~ | ~ | ~ | ~ | ✓ | ✗ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ✗ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| D7 | ~ | ~ | ~ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R2, ~ R4, ~ R8, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| D8 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| O7 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R8, ~ R13, ~ R4b |
| O8 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| O9 | ~ | ~ | ✗ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ~ | ✓ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ✗ R7, ~ R4, ~ R11b, ✗ R13, ~ R14, ~ R15, ~ R4b |
| O10 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ✗ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R11b, ~ R12, ✗ R13, ~ R14, ~ R15, ~ R4b |
| O11 | ~ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R4, ~ R13, ~ R4b |
| O12 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ~ R1c, ~ R6b, ~ R7, ~ R11b, ~ R13 |
| O13 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R13, ~ R4b |
| O14 | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R13, ~ R4b |
| O15 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ~ | ✓ | ✓ | ~ | ~ R1c, ~ R6b, ~ R7, ✗ R12, ~ R13, ~ R4b |
| O16 | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✗ | ✓ | ~ | ✓ | ✓ | ~ | ~ R4, ✗ R11b, ~ R13, ~ R4b |
| O17 | ~ | ~ | ~ | ✓ | ✓ | ~ | ✓ | ✓ | ✓ | ✗ | ✓ | ~ | ~ | ~ | ~ | ~ R1c, ~ R6b, ~ R7, ~ R4, ✗ R11b, ~ R13, ~ R14, ~ R15, ~ R4b |
| O18 | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ✓ | ~ | ✓ | ✓ | ✓ | ~ R1c, ~ R6b, ~ R11b, ~ R13 |
| O19 | ~ | ~ | ~ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ~ | ~ | ~ | ~ | ~ | ✓ | ~ R1c, ~ R6b, ~ R7, ~ R11b, ~ R12, ~ R13, ~ R14, ~ R15 |

## Evaluation
How to read the verdicts: many options are parts of a whole rather than a whole. Each is scored alone, and its record
says which composite holds it. A part that fails a verified must alone is "not applicable" alone and stays in the
composite, where the other parts cover that must.

### Rejection records
Round 2: R1b, R5, R6 replaced by R1c, R5b, R6b; R10, R11 added. Under R1c (a growing catalogue, alone, plausible pairs,
all on at the last check), O4 is the only option holding every part, so the round-1 tie with D1, A2 and E2 is
broken on a must: they hold rows only where a maze wrapper fits and no rule for growing the list. R5b removes the
need for a sealed set (B6, C3 leave O4). R10 removes the reason for real-kind worlds (A4, A6, B8, D7). R11 favours
options with a score per row. Records below cite the old IDs where their reasoning did not change: read R1b as R1c,
R5 as R5b, R6 as R6b.

Round 1's correction (superseded in round 2): R5 was read as demanding sealed instances; options that trailed on
R5 alone were rescored, which left D1, A2 and E2 tied with O4 until R1c in round 2.

Each: requirement as worded; the scenario it fails; that scenario against the other requirements; best variant; its
✗/~ cells against the leader's (O4: ~ R4).

- **O1** (one combined world). R1b (must, verified: "alone and together") and R7 (must, verified: "the difficulties
  of that stage and earlier must pass; later ones are only reported"). Scenario: at stage 1's gate the learner fails
  the world because of momentum or the picture; the result cannot say whether stage 1's difficulties pass. No other
  requirement accepts this. Best variant: every difficulty a switch, all on for the last check; that variant is
  O4's step 6. Cells: ✗ R1c, R7, R2, R11b and ~ R6b, R4, R8, against the leader's ~ R4.
- **O2** (do nothing). R8 (must, verified: "a first early warning exists before stage 1's gate"). Scenario: the
  first combined check runs after stage 2's gate. Best variant: run the planned combined world earlier; that is O1.
  Cells: ✗ R1c, R6b, R2, R8 against ~ R4.
- **O3** (hint-withholding run). R1b and R6: covers one difficulty (K23) and is an early warning only; R7 ~: a gate
  could read only that one row. Best variant: one of O4's invariance probes. Cells: ~ R1c, R6b, R7 against ~ R4.
- **O5** (generator and profile), runner-up. Rescored in round 3: R4 ~ (a variant stays within R4b's budget per pass,
  with fewer mixtures and wider uncertainty); R8 ✓ (R9 allows build effort and the gate has no date); R1c ✓ (a new
  difficulty is a new generator parameter, as it is a new wrapper in O4). Left: R2 (should) ~: a failure is traced
  through a fitted model rather than a switch. O4 leads it on R2 only, a should. Wins if failures need three or more
  difficulties together. Wins if the
  catalogue grows past what per-row probes can run cheaply, or if failures turn out to need three or more
  difficulties together.
- **O6** (search first). R4 (should) ✗: tens to hundreds of runs per search; R8 ~: the world space to search is the
  build before the first warning. Best variant: a search run rarely, its finds frozen into O4's catalogue as new rows
  (O4's growth rule). Cells: ~ R1b, R8, ✗ R4.
- **A1** (bsuite-style probes). R1c (must, verified) ~: no pairs, no rule for growing the list. Best variant: with
  switches, pairs and a growth rule, which is O4. Cells: ~ R1c, R4 against O4's ~ R4.
- **A2** (wrappers with combinations). R1c (must, verified) ~: rows only where a wrapper fits, no rule for growing the
  list. Best variant: with the growth rule, tiny worlds and a widened interface, which is O4. Cells: ~ R1c, R4
  against O4's ~ R4.
- **A3** (description language). R8 (must) ~: a language and its interpreter before the first warning. Best
  variant: O5. Cells: ~ R1c, R4, R8.
- **A4** (Kinetix). R2 (should) ~: no per-difficulty switch, a level mixes difficulties; R8 ~: conversion to
  reset-free goal reaching first; R1b, R6, R4, R5 ~ as listed. Best variant: one external family held back for stage
  3's gate (the notes' plan already holds one). Cells: ~ R1b, R6, R2, R4, R5, R8.
- **A5** (adversarial search). R4 ✗ and R7 ~ as O6. Part of O6.
- **A6** (external suites). R4 (should) ~: runs per suite (the adapters are build effort, which R9 excludes); R2 ~:
  difficulties mixed within each world; R8 ~. Best variant: one or two suites as a smoke test at stage 3. Cells:
  ~ R1b, R6, R7, R2, R4, R8.
- **A7** (IRT profile). R1b ~ alone: needs a source of worlds. Part of O5.
- **A8** (written by a model). R3b ~: a written world's truth and correctness unknown; R8 ~. Best variant: a model
  drafting probe wrappers that are then checked like any code (a way to build O4's rows, not a check). Cells: ~ on
  all.
- **B1** (covering arrays). R1b, R6, R4 ~: a design over switches, no worlds of its own. Part of O4 (step 6).
- **B2** (ODD catalogue). R1b ~, R6 ~: a catalogue, runs nothing on the learner. Part of O4 (step 2).
- **B3** (falsification). As A5. Part of O6.
- **B4** (shrinking). R1b, R6, R7 ~: acts on a failure, gives no verdict. Part of O4 (step 6) and O6.
- **B5** (mutation testing of the check). R1b (must, verified) ✗ alone: checks the check, not the learner. Part of
  O4 (step 4).
- **B6** (sealed holdout). R1c ✗ alone: holds no worlds. No longer part of O4: R5b needs no seal.
- **B7** (metamorphic oracles). R1b ~: only difficulties expressible as a transformation; R4 ~: paired runs. Part of
  O4 (step 3).
- **B8** (real targets). R2 ✗ (should): a real target mixes unknown difficulties; R4 ✗; R8 ~: no physical robot
  exists (`GOALS.md`), games need adapters. Best variant: A4/A6's held-back family. Cells: ✗ R2, R4.
- **C1** (equivalency clustering). R2 ~: a rotating representative hides which member fails. Best variant: a way to
  cut O4's run time (R4) once the catalogue is large. Cells: ~ R1b, R6, R2.
- **C2** (Q-matrix). As A7. Part of O5.
- **C3** (sealed templates). R4 ~, R8 ~: every probe a template. No longer part of O4: R5b needs no seal.
- **C4** (titration). R4 ✗: a search per dial. Best variant: titrate only the rows that fail at the fixed strength.
  Option within O4.
- **C5** (fractional factorial). As B1: R1b, R6, R4 ~. Part of O4.
- **C6** (controls and provocations). R1b ~: one control per named cue; R7 ~: no stage tags of its own. Its
  controls are O3-like probes, its provocations are probes. Part of O4.
- **C7** (graded prompting). R1b, R6, R7 ~: a diagnostic, not a verdict; R4 ~: extra runs per level of help. Best
  variant: a diagnostic after a failure. Cells: ~ R1b, R6, R7, R4.
- **C8** (embedded audit). R5b ✓ for the variant that picks no setting on the event scores. R7 ~: events inside
  training worlds have no stage rows to gate on; R2 ~: events interleave; R8 ~: events built into every world first;
  R11 ~: no per-row score. Cells: ~ R1c, R6b, R7, R2, R8, R11.
- **E1** (derived properties). R6, R7 ~: runs nothing, gives no verdict. Best variant: the rule that grows O4's
  catalogue (a world whose properties no row covers gets a row).
- **E2**, **D1** (dial wrappers). R1c ~, as A2. O4 is their best variant. Part of O4 (step 3).
- **E3**, **D6** (falsification). As A5. Part of O6.
- **E4** (POET archive). R4 ✗, R7 ~, R8 ~: the heaviest and slowest. Best variant: O6's rare search.
- **E5** (assumption ledger with monitors). R1b, R6, R7 ~: flags, does not score. Best variant: the register of O4
  step 1, with monitors added where cheap.
- **E6**, **D2** (invariance). As B7: R1b ~, R4 ~. Part of O4 (step 3).
- **E8** (measurement layout). As A7. Part of O5.
- **D3** (register). R1b (must, verified) ✗ and R7 ✗ alone: says what may fail, not whether the learner handles it.
  Part of O4 (step 1), and the first early warning.
- **D4** (mini-suite). As A1: R1c ~, R4 ~. Part of O4 (step 3, where no wrapper fits).
- **D5** (generator). As O5.
- **D8** (offline probes). R1b, R6, R7 ~: says which part fails on given data. Best variant: the diagnostic after a
  probe fails (R2). Cells: ~ R1b, R6, R7.

- **O7** (stage 2's games now). R1b ~: stage 2's difficulties only; R8 ~: the learner needs a form for a game's
  buttons first. Best variant: O4's stage-2 rows are these games, as the plan defines them. Cells: ~ R1b, R4, R8.
- **O8** (interface contract audit). R1b ~, R6 ~, R7 ~: says what cannot run, not what is handled. Part of O4 step 1,
  next to the register.
- **O9** (widen stage 1's gate). R7 (must, verified: "later ones are only reported") ✗ as must-pass rows. Best
  variant: report-only rows at stage 1's gate, which is O4's early warning.
- **O10** (theory review). R1b ~, R6 ~, R7 ~: no verdict. Part of O4 step 1.
- **O11** (combined world with switches). R1c ~: no rule for growing the list (pictures and buttons need the widened
  interface in O4 too, so that does not count against it). R8 ✓ like O4 (the cost of composable wrappers is O4's too). It is O4's step 6.
  Cells: ~ R1c, R4 against O4's ~ R4.
- **D7** (JAX collections unchanged), unfolded from A6 after the bias check: a thin adapter, but the learner still
  needs reset-free goal reaching and coverage from each, so R8 ~ and R4 ~ as A6; R2 ~: worlds mix difficulties.
- **E7** (knockout panel), unfolded from B5: besides validating probes, it diagnoses a failing learner by matching
  its pattern of scores to a knockout's (R2 ✓). R1b ✗ alone: needs probes to run on. Part of O4 step 4.

- **R11b ~ (was R11) for options without a score per row** (D3, O8, O10, E1, E5, B2, B4, B5, E7, D8, A4, A5, A6, B3, B8, D6,
  D7, E3, E4, O6, A8): they give no score per catalogue row that one rule could be applied to (an audit, a search's
  finds, or a world mixing difficulties). O5 ~ R1c: the generator's parameters are fixed when it is built; a new
  difficulty means rebuilding it. C4 ~ R6b: titration gives a margin, not a warning at a fixed cost.
- **O12** (risk-ranked catalogue, FMEA-style, from the round-2 bias check): rows ranked by likelihood x harm of
  finding out late x probe cost, runs spent top-down. A way to meet R4 inside O4; R1c ~ alone (no probes).
- **O13** (rotating probes across confirmed agents, bias check): each confirmed agent runs a few rows, coverage builds
  over time. A way to meet R4 inside O4; R6b ~: a row's warning comes only when its turn comes.
- **O14** (short-budget proxy probes, bias check): read a part's error against the truth early in a run instead of J
  at the end. A way to meet R4 inside O4 where the truth swap exists; R11 ~: a proxy is not J.
- **O14** (proxies), rescored in round 3: R12 was stretched (a proxy read early in a run from scratch is still learning
  there) and a proxy can be compared with the knockout's proxy (R11b). Left: R1c ~: a proxy needs a truth swap, which
  every wrapper drops (`true_steps`, `true_step` = None, `environment.py:188`, `:249`, `:272`). Compatible with O4.
- **C1** R6b ~: one rotating representative per group warns about the group, not each row.
- **A4** R5b rescored ✓: using external worlds does not pick numeric settings.
- **O15** (transfer only, bias check). R12 (must, verified: "handles" means learning from scratch; the owner: "The
  carry-over can probably handle fewer situations") ✗. No other requirement accepts carrying over. Best variant: a
  carry-over score reported beside a row's run, as a diagnostic. Not applicable.

- **O16** (the plain-world drop). R11b (must, verified: the knockout as base) ✗ as worded. Scenario it would fix: under
  R11b and R14, rows whose difficulty no part of the learner addresses never get a knockout, so they are never gated,
  which is the owner's worry itself (round-3 bias check, verified against `config.py:60-129`). Put to the owner.
- **O17** (upper anchor). R11b ✗ as a pass base; useful as O4's diagnostic for R2 once wrappers keep the truth swaps.

### Harms of the leader (O4), a few steps ahead
1. **False assurance.** A catalogue is a list; a difficulty nobody listed is not probed, and "all rows pass" reads as
   "ready". R1b asks beyond the written stages. Guard: the growth rule, and a rare search (O6) whose finds become rows.
2. **Stand-ins easier than the real thing.** Momentum on the maze is not momentum on an arm; passing the wrapper may
   not carry. Wrappers on a 2-D point maze also carry stage 1's own structure, which is what the owner fears
   misleads (bias check). Guard: the knockout of step 4 shows the probe catches the missing capability; the notes' stage 3 still
   runs real bodies.
3. **The check becomes a training set.** Early warnings exist to steer the design, which R5b allows; the guard is
   that no numeric setting is picked to pass a probe. If a probe's pass is reached by numbers anyway, the row shows
   nothing. Guard: the run record names the settings, and a review at each gate checks none was chosen on a probe.
4. **Probes inherit the hints.** A wrapper on a world that still supplies `step_scale` and `moves_observation` tests
   less than it claims (the draft's A1 to A3). Guard: probes run with hints withheld once O3 shows the learner can.
5. **Run time creep.** 27 rows x 2 seeds x pairs grows; R4. Guard: fixed strength for the warning, titration (C4)
   only for failing rows, equivalency groups (C1) once the list is long.
6b. **The last check is not all difficulties** until the interface takes a picture and a game's buttons (bias check).
6. **Approximate truth hides small failures** where truth is approximate (K13, K17, K19 to K21 in the draft). Guard:
   the knockout must score clearly worse under the same approximate truth.
7. **Gate wording.** R7 in a gate is a change to `PLAN.md`, the owner's file. Until stages 3 and 4 are in
   `PLAN.md`, a stage-1 or stage-2 gate demands only rows it already gates on; the new value is the reported later
   rows, the early warning (bias check).
8. **The interface is itself a stage-1 assumption.** Unit-ball actions, bounds, `step_scale` and `moves_observation`
   (`environment.py:7-17`) cannot express a game's buttons or a picture without widening the interface; O4's
   step 1 (contract audit, O8) names this before any probe is built.

### Reversibility
All options are tooling: cheap to change, except sealed instances (one-way once seen, as with the held-out layouts)
and options whose worlds are defined by a generator or language (A3, D5, O5: costly, the worlds live in its format).

## Open questions
(none; the owner chose to move to the decision on 2026-11-28)

Known gaps: R14b leaves a row ungated only where the learner fails its plain world and no crippled learner exists; the last check lacks pictures and buttons until O4 widens the interface.

Decided by Claude (how to measure, the owner's rule of 2026-11-24), to be reported: a probe row at a gate runs in the
stage's condition on the gate's layouts with three seeds; for the early warning, one layout and two seeds. "Plausible
pairs": two rows whose register entries touch the same assumption, or whose wrappers act on the same part of the
state. The cost of one gate-condition probe is not measured yet; it is the first thing the plan measures (harm 5).

## Sources
| Claim | Source (URL or `file:line`) | Date | Reliability |
|---|---|---|---|
| The learner reads `step_scale`, `moves_observation` and the observation bounds from the environment | `collection.py:260-264`, `:303`; `time_to_goal.py:86`, `:101`, `:205`; `graph.py:287` (read 2026-11-28, `07e7608`); generator D's report agrees | 2026-11-28 | verified (code) |
| Time targets under 2 steps do not count where actions move the observation | `time_to_goal.py:23`, `:84-86`; `FINDINGS.md:76` | 2026-11-28 | verified (code and finding) |
| The variants are wrappers that add one change each | `environment.py:168-275` | 2026-11-28 | verified (code) |
| bsuite: targeted diagnostic experiments per core capability, automated summary | https://arxiv.org/abs/1908.03568 ; https://github.com/deepmind/bsuite | 2026-11-28 | verified (paper and repository listing) |
| realworldrl-suite implements challenges (delays, noise, perturbations, constraints) as switchable settings on continuous control | https://arxiv.org/abs/2003.11881 ; https://research.google/blog/a-simulation-suite-for-tackling-applied-reinforcement-learning-challenges/ | 2026-11-28 | verified (paper and blog) |
| Kinetix: open-ended 2-D physics in JAX; MIT licence | https://arxiv.org/abs/2410.23208 ; licence only from an aggregator | 2026-11-28 | existence verified; licence unverified |
| No physical robot exists | `GOALS.md` (Goal 1: "None in particular") | 2026-11-28 | verified (doc) |
| Covering arrays / fractional factorials test all pairs in few runs | generators B and C (NIST ACTS, MOST); standard design-of-experiments | 2026-11-28 | unverified here (standard, not deciding) |

## Round checklist
Checklist:
- [x] Log (first round): its path in the report; new or resumed, and what was outdated (n/a: round 3)
- [x] Problem (first round): confirmed by the user (the line in *Problem*) (n/a: round 3)
- [x] Scope: split, widened or unchanged (unchanged)
- [x] Requirements: new or changed ones, each a need (no mechanism) with reason, source, priority and verified (R11b, R12, R13, R14, R15, R4b)
- [x] Replaced requirements: new IDs, old rows moved; options re-checked from the old matrix column (R11 moved)
- [x] Written requirements: evidence found for each (commit, decision log) (none new)
- [x] Deciding unverified requirements: asked this round, or assumptions after "can't answer" (question 1)
- [x] Options: added, by the categories of Phase 3 (O16-O19 from the round-3 bias check)
- [x] Searches: recorded in the round's entry; or "no web search", said in the report (no web search)
- [x] Deciding claims: cross-checked against a second source, or marked unverified (none new)
- [x] Matrix: updated
- [x] Rejection records: one per trailing or not applicable option (scenario, best variant, leader's cells compared)
- [x] Harms: scenarios for the leading option (run budget harm 5 now met by R4b's ranking)
- [x] Reversibility: every option rated; one-way means extra stress-testing, said in the report
- [x] Draft and stress test: of the leading option; the draft's path in the report (no spike: owner's "Not yet")
- [x] Bias check: findings in the log and the report; or "not independent"
- [x] Rejection check: findings in the log and the report; verdicts corrected
- [x] Ranking change: recorded (O4 leads; O5 closer, behind on R2 only; O15 not applicable on R12; O12, O18, O19 join O4)
- [x] Report: what changed, recommendation, runner-up, must rejections, the checks' findings
- [x] Questions: deciding unverified ones first, ordered by ranking impact, through the question tool, remarks last
- [x] Pushback: if the user picked a worse option, asked what makes it better (R11b: question 1 names the harm)

## Rounds
- Round 1 (2026-11-28): 40 options from five generators, six of Claude's, five from the bias check; O4 (the ladder) leads, tied with D1/A2 on requirement-cited cells; O5 (generator and profile) runner-up; O1 not applicable on R1b and R7, its best form O11 trails as O4's step 6. Full entry in `later-stage-difficulties-check.rounds.md`.

## Decision
Reviewed (2026-11-28, owner: "Approved, commit it and start the plan")

**Choice: O4, the ladder**, with the parts the owner's answers fixed:
1. *Register* (D3, O8, O10, O19): what the learner and the environment interface assume about the world, each
   assumption tied to the difficulty that breaks it, with a prediction written before each probe runs. No runs.
2. *Catalogue* (B2, O18, draft `later-stage-difficulties-check.drafts/r1-catalogue-and-register.md`): one row per
   difficulty of goals 1 and 2, tagged with its stage (or none: gated at the last gate, R15). It grows whenever a
   finding or a plan names a difficulty no row holds (R1c). Its first rows are the worlds that already hold later
   difficulties (the cars, headwind, the maze variants), with findings 66 to 70 as their first results.
3. *Probes*: one per row, a world holding the difficulty: a wrapper where one fits (D1; stand-ins allowed, R10), a
   tiny world where none does (D4), stage 2's games for stage 2's rows (O7); the interface widened so that a game's
   buttons and a picture can be rows. "Handles" = the learner learns it from scratch in the stage's condition (R12).
4. *Pass rule* (R11c, O16): within one fixed share of the learner's own plain-world score; where it fails the plain
   world, clearly better than a crippled learner (B5/E7, R13 should). Otherwise reported only (R14b).
5. *Gate use* (R7, R6b): a gate reads the rows of its stage and earlier; later rows are reported. A proposal to the
   owner for `PLAN.md`, not made by Claude.
6. *Together*: plausible pairs (rows touching the same assumption or the same part of the state) by a screening
   design (B1/C5); all on at the last check (O11), shrunk to its cause on failure (B4).
7. *Run time* (R4b, O12): each pass within a fixed budget, rows ranked by likelihood x harm of finding out late x
   probe cost. Early warning on one idea layout with two seeds; gate rows on the gate layouts with three seeds
   (Claude's decision under the how-to-measure rule).

**Why** (each on a requirement the owner confirmed on 2026-11-28):
- It is the only option that checks difficulties alone, in plausible pairs and all together, with a rule for growing
  the list (R1c, must); options without the growth rule or rows beyond the maze trail on it (D1, A2, E2, A1, O11).
- Every row has a stage tag and one pass rule, so a gate can demand its own and earlier rows and only report later
  ones (R7, R11c, R15, musts).
- One switch per difficulty traces a failure to its cause (R2, should); this is where it leads the runner-up O5.
- A first early warning exists without building anything (R8, must): the register and the existing worlds as rows.
- Run time is bounded per pass and goes first where a late surprise costs most (R4b, should).

**Rejected** (each record in *Evaluation*):
- O1, one world with every difficulty: it cannot check a difficulty alone or say which stage's rows pass (R1c, R7,
  R11c, musts). Its best form, every difficulty a switch, is O4's last check (O11).
- O2, doing nothing: no warning before stage 2's gate (R8, must).
- O9, later difficulties as must-pass rows of stage 1's gate: contradicts R7 (must).
- O15, carrying over from stage 1: "handles" means learning there (R12, must).
- O5, generator and profile (runner-up): traces failures through a fitted model, not a switch (R2, should); wins if
  failures need three or more difficulties together.
- O6, search first: tens to hundreds of runs per search (R4, should); kept as an occasional source of new rows.
- External suites and real targets (A4, A6, D7, B8): difficulties mixed within each world (R2) and run time (R4);
  stand-ins are allowed (R10), so their fidelity gains no requirement.
- A sealed held-out set (B6, C3): not needed, since only picking numeric settings is forbidden (R5b).

**Known gaps**
- Stand-ins on the 2-D maze carry stage 1's own structure; a pass on one is weaker evidence than a pass on a world of
  the real kind (R10 accepts this).
- Design changes after a warning can fit the design to the probes (R5b allows them); the gate layouts 04 to 12, not
  used for ideas, are the guard.
- The cost of one probe in the stage's condition is not measured; with R12 it may be large (finding 66: the cars do
  not move in 12,000 steps).
- The last check lacks pictures and buttons until the interface is widened.
- Every wrapper drops the truth swaps (`true_steps`, `true_step`), so diagnostics that use them (O14, O17, D8) need
  wrappers that keep them.

**Plan** (implemented only after the owner's review)
1. The register and the interface's contract (no runs), with predictions per row: a notes file next to this log.
2. The first rows from what exists: the cars, headwind and the maze's variants tagged by stage, findings 66 to 70 as
   their first results; reported beside stage 1's work.
3. The cost of one probe in the stage's condition, measured once (the known gap on run time).
4. Wrappers that nest on any world and keep the truth swaps where they can (`with_noise` and `with_random_step` nest
   already; `variant_from_params` and `world()` limit them).
5. Rows by risk rank: the environment's hints withheld (O3) first, then momentum and delay; a crippled learner where
   the learner has a part for the row.
6. Pairs by the screening design; the all-together last check after stage 2's gate, as `PLAN.md` has it.
7. A proposal for `PLAN.md`'s gates once rows exist.
8. Ask the owner what using the first rows showed; amend *Decision* or reopen a round.

**Progress on the plan**
- Step 1 done 2026-11-28: `later-stage-difficulties-register.md` (the interface's contract, eleven assumptions, ten
  predictions written before any probe).
- Step 2 done 2026-11-28: `later-stage-difficulties-catalogue.md` (eight rows from existing worlds with their first
  results from findings 34 and 65 to 71; nineteen rows to build in risk order, K23 first).
- Step 3 done 2026-11-28 from existing run records (no new run): an early-warning probe costs about 3 to 5 minutes
  (4 seeds x 12,000 steps in 296 s alone on the GPU); a gate probe of 27 members is estimated at about half an hour,
  unmeasured (catalogue, *The cost of a probe*).
- Step 4 done 2026-11-28 (`89ffe2d`): variants nest around any world (`environment.nested`, `--variant a+b`); the
  maze's own stay the maze's; nested variants draw with their own salts; the noise variant keeps the true time and the
  random step the true step.
- Step 5, pass 1 done 2026-11-28: six variants in `gcrl.difficulties`; hints withheld, momentum and delay fail, the
  embedding and a stuck sensor pass, dead action dimensions cannot run (findings 73 to 77); the register 3 right, 2
  wrong. `gcrl results` read a variant's stored observations with the plain world's map; fixed (`c5d8d5a`).
- Step 6: no pairs in pass 1 (each plausible pair holds a failing row); the all-together check waits for stage 2's
  gate, as `PLAN.md` has it.
- Step 7: the proposal for `PLAN.md` is below.
- All of it merged into main as `d27f5fd` (findings renumbered 73 to 77 after another session's 72); working
  tree and branch removed.
- Step 8: asked the owner what pass 1 shows.
- `APPROACH.md` committed as `043b1b6` on `work/later-difficulties`; merging into main was refused by the session's
  permission check and waits for the owner.

**Proposal for `PLAN.md` (step 7): applied on the owner's word, 2026-11-28 ("Apply the PLAN.md gate proposal")**
Under *Stages*, after its second paragraph:

> From stage 1 on, a check of later difficulties runs beside the stages (`APPROACH.md`, *Later difficulties, checked
> from stage 1 on*): one row per difficulty of goals 1 and 2, each tagged with the stage that holds it or none. A row
> passes when the learner, learning from scratch in a world with the difficulty, keeps its score within a factor
> 1.5 of its score on the same world without it, on the steps to see 95 % of F and on the mean $J^{\text{record}}$
> of the last five evaluations; where it fails that plain world, it must instead beat a learner lacking the part
> the row tests by more than the spread between seeds, and a row with neither is reported only. At each gate the
> rows of that stage and earlier must pass, on the gate's layouts with three seeds; later rows are reported next to
> the gate; rows of no stage are gated at the last gate.

And in stage 1's gate, the bullet on the cars becomes: "The cars and the other rows of the later-difficulties check:
reported next to the gate, the rows tagged with stage 1 by the check's rule."

**Open child decisions**
- The gate wording in `PLAN.md`: decided and applied 2026-11-28.
- How the interface is widened for a game's buttons and a picture (with stage 2's discrete form).

Decision checklist:
- [x] Stop condition: no new requirements, no ranking change, nothing deciding left unverified (round 3 replaced R11b with R11c, adopting O16 into the leader without a ranking change; nothing unverified; the owner chose to move on)
- [x] Why and Rejected: each on a requirement the user confirmed; confirmed by the user (2026-11-28, "Yes, as stated")
- [x] Known gaps and open child decisions: listed in *Decision*
- [x] Documentation: updated where the rule takes effect; overstated requirements corrected; commit message proposed (`APPROACH.md` in `.worktrees/later-difficulties`; notes `long-term-plan.md` C11 and *Changes to `APPROACH.md`*, `TODO.md`, `CLAUDE.md`; no written requirement overstated: `PLAN.md`'s combined world stays as the owner wrote it; commit `docs(approach): later difficulties checked from stage 1 on`)
- [x] Out of scope: noted where open work is kept (`TODO.md` item; child decisions in *Decision*)
- [x] Overview: choice, pros and cons, rejected, gaps, plan, files
- [x] Review: in open chat; nothing implemented before it
