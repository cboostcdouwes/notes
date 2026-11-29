# Later-stage difficulties check: options through theory and nature (r1)

Lens: control and decision-process theory, environment design, and how evolution, animal research and other engineering fields find out early whether something will cope with conditions it has not yet met. Options are not ranked.

## The problem under other names

- **Control theory: plant-class assumptions.** An adaptive or learning controller works only for a *plant class*: relative degree, minimum phase, small-time local controllability, observability, bounded delay, and so on. The question "which later difficulties does the learner handle" becomes "which plant-class properties does the learner silently assume, and which worlds violate them". The classic warning case is the Rohrs counterexample, where unmodelled dynamics outside the assumed class make proven adaptive controllers diverge.
- **Formal methods: falsification.** For cyber-physical systems, the field searches a parameterised input space for a counterexample that breaks a specification, scored by a robustness margin. Here the specification is "reaches commanded goals and covers the world"; the counterexample is a world.
- **Aerospace and electronics: qualification and HALT.** Qualification shows that a design keeps a margin over the expected environment envelope. HALT steps stresses past the specification until the unit fails, to find the operating limit before the field does. "Test Like You Fly" lists every way the test differs from the mission as a risk.
- **Structural engineering: load cases.** The design is checked against an enumerated set of combinations: one leading action at full value and the accompanying actions at reduced (ψ) values, with the envelope taken over all combinations.
- **Drug discovery: fail early, and the predictive validity of assays.** Cheap early assays (ADMET, animal models) are trusted only as far as they predict late failure. Each assay's predictive validity is checked against known positives and known negatives.
- **Evolution: canalisation and cryptic variation.** A buffered phenotype hides fragility that appears only under a decanalising stress such as heat shock or an Hsp90 knockout. Exaptation is the other side: a trait that turns out to serve a condition never selected for.
- **Finance: reverse stress testing.** Instead of applying listed scenarios, start from the failure point and search for the combinations of conditions that reach it.
- **Software testing: combinatorial interaction testing and metamorphic testing.** Most faults are triggered by one or two factors, so covering arrays test all t-way combinations cheaply. Metamorphic testing checks relations between outputs when no exact oracle exists.
- **Psychometrics: capability profiles.** Item response theory and "measurement layouts" infer an ability per dimension from performance on mixed items, each annotated with its demands.

**Wider:** "Will competence learned on worlds W transfer to an unknown distribution of worlds?" This is external validity or zero-shot generalisation, and here it covers the long-term goals themselves.

**Narrower:** "For each written difficulty, does a minimal instance of it pass?" That is a unit-test battery with one world per difficulty.

**Inverted (the need goes away):**
- (a) The learner states its own assumptions, so the check is to verify the list rather than discover it.
- (b) The difficulty catalogue is derived from a theory of what makes a decision process hard, not listed, so "beyond the written stages" is covered by construction.
- (c) Stage 1 is reordered so that its worlds already hold every difficulty at a tiny scale, and later stages only add scale.

## Worked-out options

E1. Derived property catalogue: compute each world's decision-process properties analytically and map failures as regions in that property space
  - **What:** The difficulty catalogue is not a list. It is the product of property axes from control and MDP theory:
    - controllability class: holonomic, nonholonomic, small-time locally controllable (STLC) or not, with or without reverse
    - observability: the state follows from one observation, from a history, or not at all
    - stochasticity: none, or noise that is aleatoric, heteroscedastic, or adversarial (noisy-TV)
    - reversibility: everywhere, or with one-way or absorbing regions
    - drift: none, or bounded but pushing against the controls (wind)
    - delay in observation or action
    - hybrid or discrete modes: contacts, doors, keys, game state flags
    - action space: continuous, discrete or factored
    - dimension
    - non-stationarity
    - scale measures: diameter, maximum expected hitting cost, mixing time
  - Each world, written or found later, is placed in this space by analysis or cheap estimation:
    - controllability by the Lie algebra rank condition (Chow's condition): the Dubins car without reverse is not STLC
    - reversibility by reachability graphs on a discretisation
    - diameter and hitting cost by shortest paths on a fine grid, which also gives the approximate truth for goal cost
  - Any robot or game is then described by its coordinates. The question becomes "which cells of the property space has the learner been checked in, and with what score". Untested cells are visible as gaps. Each stage owns a set of cells: at its gate those cells must pass and the rest are reported (R7).
  - **Tracing (R2):** a failure maps to the property coordinates of the world that failed, and worlds that differ in one coordinate isolate the cause.
  - **Sources:**
    - Lie algebra rank condition and car controllability: https://modernrobotics.northwestern.edu/nu-gm-book-resource/13-3-2-controllability-of-wheeled-mobile-robots-part-4-of-4 ; https://lavalle.pl/planning/node835.html
    - MDP hardness measures (diameter, mixing, hitting cost): https://arxiv.org/pdf/2210.13075 ; https://ar5iv.arxiv.org/html/1907.02114
    - Rohrs counterexample (plant class broken by unmodelled dynamics): https://doi.org/10.1109/TAC.1985.1104070
  - **Cost:**
    - Build: a written property schema plus per-world analysers. Grid reachability and diameter are cheap for 2D worlds; for screens and games the properties must be annotated by hand or estimated.
    - Run time: no extra learner runs. It organises the runs that other options make.
    - Risk: the axes are a theory, and a difficulty outside the theory stays invisible. This is the same limitation as the written list, one level up.

E2. Dial wrappers with covering arrays and step-stress limits (materials testing / HALT)
  - **What:** Each difficulty becomes a wrapper with one dial that can be applied to any base world (the stage-1 maze now, a game later):
    - observation noise scale
    - share of noisy area
    - action noise
    - one-way fraction
    - drift strength
    - minimum turning radius
    - action delay
    - action discretisation, or a discrete control set
    - sticky or dropped actions
    - irrelevant observation dimensions
    - non-stationary dynamics
  - **Alone:** step each dial up from zero until reach or coverage falls below a threshold. Report the *operating limit* per dial and the margin over the level the target stage needs. This reports "how far from failing", not pass or fail, which suits an early warning.
  - **Together:** a strength-2 or strength-3 covering array over the dials, at levels just under the single-dial limits. NIST's data suggests most interaction faults involve two or three factors. Alternatively, use the load-case rule: one leading dial at full level and the others at a reduced ψ fraction.
  - **Gates (R7):** each dial carries the stage that must reach a stated level; later dials are reported only.
  - **Sources:**
    - MDP Playground (independent hardness dimensions as wrappers, including for Atari and MuJoCo): https://arxiv.org/abs/1909.07750v5
    - Real-World RL suite challenge wrappers (delay, noise, dropped and stuck actions): https://research.google/blog/a-simulation-suite-for-tackling-applied-reinforcement-learning-challenges/
    - HALT step stress, operating and destruct limits: https://en.wikipedia.org/wiki/Highly_accelerated_life_test
    - NIST combinatorial testing (covering arrays, ACTS): https://csrc.nist.gov/projects/automated-combinatorial-testing-for-software
    - EN 1990 load combinations: https://skyciv.com/?p=14273
  - **Cost:**
    - Build: one wrapper per dial, mostly small. The turning-radius and one-way wrappers need world-specific code.
    - Run time: a step search costs about log₂(levels) runs per dial. A strength-2 covering array over about 10 three-level dials needs about 15–20 runs, all of which can use short runs on one maze.
    - Risk: wrappers bolted onto a base world may not resemble how the difficulty shows up in real robots or games.

E3. Falsification / reverse stress test: an optimiser searches a parameterised world generator for the smallest world the learner fails
  - **What:** Start from the failure ("reach cost above X after N steps" or "coverage below Y") and search backwards for the conditions that cause it. The search space is a world generator whose parameters span E2's dials plus layout: corridor lengths, dead ends, one-way placements, wind regions, noise patches.
  - The search uses Bayesian optimisation or CMA-ES on a robustness margin, such as the learner's score minus the threshold, as in cyber-physical falsification.
  - A solvability check keeps the found worlds fair. It is a planner on the known world, which gives an approximate truth (R3b) and plays the role of PAIRED's antagonist: a world counts only if the planner reaches the goal.
  - **Output:** a short list of minimal counterexample worlds, each a concrete description of a later-stage difficulty the learner does not handle. Shrinking the counterexample one parameter at a time, as property-based testing does, names the cause (R2).
  - **Sources:**
    - CPS falsification with Bayesian optimisation and conjunctive requirements: https://arxiv.org/html/2209.06735v3 ; https://arxiv.org/html/2403.05925v2
    - Reverse stress testing (start from failure and find the scenarios): https://www.icaew.com/technical/audit-and-assurance/professional-scepticism/how-to-do-rst-and-case-study ; https://www.ecb.europa.eu/pub/pdf/scpwps/ecb.wp2941~28e2ec1e42.it.pdf
    - PAIRED's solvable-adversary idea: https://arxiv.org/pdf/2012.02096
  - **Cost:**
    - Build: a parameterised generator, an oracle planner, and the optimiser loop.
    - Run time: each evaluation is one learner run, and a search takes tens to hundreds of them. That is expensive against R4 unless runs are short and batched. It suits the after-gate last check better than a frequent early warning.
    - R5: counterexamples must not feed back into tuning, so they are logged and frozen, or rotated.

E4. Open-ended failure archive: a POET-style generator grows a diverse catalogue of worlds that break the learner, so the catalogue is derived rather than listed
  - **What:** Instead of the single worst case (E3), keep an archive of worlds that meet a *minimal criterion*: solvable by the oracle and failed by the present learner. Rank new candidates by novelty of their property vector (E1 axes) or of the learner's failure behaviour.
  - The archive is the living list of "difficulties the learner does not yet handle". Clustering it gives named difficulty families, some of which nobody wrote down.
  - Re-running archived worlds on each new learner version shows which families were fixed. This is the after-gate last check.
  - A game version mutates VGDL-style rule sets, so discrete controls and game mechanics such as keys, pushing and timers enter the archive alongside continuous worlds.
  - **Sources:**
    - POET and Enhanced POET (minimal criterion, novelty, domain-general environment novelty): https://arxiv.org/pdf/1901.01753v2 ; https://ar5iv.labs.arxiv.org/html/2003.08536
    - VGDL rule and level generation: https://www.kmjn.org/publications/GeneratingVGDL_CIG15.pdf ; https://arxiv.org/html/2404.08706v1
  - **Cost:**
    - Build: medium to high, with a mutation operator, novelty measure and archive.
    - Run time: open-ended. It can run as a low-priority background job on idle compute, which helps R4. One learner run is needed per candidate.
    - Gate use: archived worlds are tagged by stage by hand.
    - Risk: novelty search can fill the archive with trivial variants of one failure.

E5. Assumption ledger with runtime monitors: the learner states the assumptions each component relies on and checks them online in every world
  - **What:** This inverts the problem. Each learner component carries an assume-guarantee contract, for example:
    - the transition model assumes the next observation is unimodal given the observation and action
    - the goal-distance estimate assumes reachability is symmetric
    - the explorer assumes prediction error falls with visits
    - the planner assumes any action can be undone within k steps
    - the observation is assumed to be the state
  - Each assumption gets a cheap monitor that runs during training: residual multimodality, a ratio of forward and backward reach estimates, error that does not fall in a region (the noisy-TV signature), revisit failures, the rank of the observation history.
  - Any world, written or not, robot or game, then reports which assumptions it violates and where. A failure comes with a named assumption (R2), and an assumption that is *never* violated in the stage-1 worlds but is plainly violated by a goal-1 or goal-2 condition is the early warning.
  - **Sources:**
    - Assume-guarantee assumptions for learning-enabled systems, used for run-time monitoring: https://arxiv.org/pdf/2305.18372
    - Monitoring verification assumptions with accumulated confidence: https://ar5iv.labs.arxiv.org/html/2111.03782
    - Caution that out-of-distribution signals are not the same as failures: https://arxiv.org/pdf/2504.13478
  - **Cost:**
    - Build: per component, writing the assumption down is cheap; a sound monitor is medium.
    - Run time: almost zero, because monitors ride along on runs made anyway (R4).
    - Risk: unstated assumptions stay unmonitored, so this complements an external catalogue rather than replacing it.
    - R5: monitors do not tune settings, so they are safe.

E6. Metamorphic relations: world transformations under which the score should stay the same (or change in a known direction), so no exact truth is needed
  - **What:** Instead of asking "is the score good", ask whether it is *invariant* under transformations that a general robot or game learner must tolerate:
    - permute or relabel action dimensions
    - replace continuous controls by a discrete set, or by a game's own key bindings
    - rescale time (control period)
    - add irrelevant or distractor observation dimensions
    - rotate or mirror the world
    - re-encode the observation (pixels instead of coordinates)
    - add a constant drift and compensate for it in the goal cost
  - A drop under a transformation names the assumption it broke (R2), for example a hidden dependence on the action layout or on the time step. Relations need only paired runs, not an oracle (R3b).
  - The transformations are drawn from what differs between goal 1 (any robot body) and goal 2 (any game's controls). That makes this the most direct test of "its own controls, discrete ones included" from stage 1 on.
  - **Sources:**
    - Metamorphic testing of deep RL agents (MDPMORPH): https://conf.researchr.org/details/ase-2025/ase-2025-tool-demonstration-track/30/Metamorphic-Testing-of-Deep-Reinforcement-Learning-Agents-with-MDPMORPH
    - Metamorphic relations for RL policies (IJCAI 2025): https://www.ijcai.org/proceedings/2025/0696.pdf
    - Metamorphic relations via relaxations: https://conf.researchr.org/details/issta-2022/issta-2022-technical-papers/34/Metamorphic-Relations-via-Relaxations-An-Approach-to-Obtain-Oracles-for-Action-Polic
  - **Cost:**
    - Build: each transformation is a small wrapper.
    - Run time: two runs per relation on one maze, so a handful of relations stays cheap.
    - Risk: it checks invariances only, not whether the learner copes with a new kind of dynamics.

E7. Knockout reference panel: deliberately crippled learners, each missing one capability, validate that every check world tests what it claims and diagnose failures by signature
  - **What:** This borrows two ideas.
    - From drug discovery, an assay must show *predictive validity* against known positives and negatives.
    - From genetics, a knockout (Hsp90 or a gene) reveals what a buffered phenotype depended on.
  - Keep a panel of reference learners next to the real one: the full learner, and versions with one capability removed. Examples are no memory or history, a deterministic model only, no reversibility assumption relief, a continuous-action-only planner, and no handling of a stochastic model.
  - A world is accepted as the check for difficulty d only if the knockout for d fails it and the full reference passes it. Without that, the world tests something else, or nothing.
  - When the real learner fails, its pattern of scores across worlds is compared with the knockouts' patterns. The closest knockout names the probable missing capability (R2). This is differential diagnosis by signature.
  - The panel also checks that a stage-1 proxy world predicts the later-stage world: both must fail with the same knockout.
  - **Sources:**
    - Predictive validity and attrition, with known positives and negatives as benchmarks: https://pubmed.ncbi.nlm.nih.gov/25541546/ ; https://www.nationalacademies.org/read/13530/chapter/3
    - Fail-early ADMET screening and its endpoint reliability: https://www.ncbi.nlm.nih.gov/pmc/articles/PMC2697629/
    - Canalisation and hidden fragility revealed by knockout or stress: https://en.wikipedia.org/wiki/Canalisation_(genetics) ; https://unifr.ch/bio/en/assets/public/Research/Thomas-Flatt/Flatt%202005%20QRB.pdf
  - **Cost:**
    - Build: one ablation flag per capability, cheap when the learner is modular.
    - Run time: the panel runs once per world when the world is added (validation), not on every check. Diagnosis reuses those stored score patterns.
    - Risk: a knockout is only as good as the separation of capabilities in the learner.

E8. Capability profile by Bayesian measurement layout: infer an ability level per difficulty from many cheap mixed worlds, each annotated with its demands
  - **What:** Annotate every world with how much of each difficulty it demands. These are E1's coordinates or E2's dial levels.
  - A hierarchical Bayesian model, an item-response-style measurement layout, infers the learner's *ability* on each difficulty and its robustness, together with their uncertainty. It uses results from many short, mixed worlds rather than one clean world per difficulty.
  - Alone and together come from the same model: interaction terms show where two difficulties combine worse than each alone. The posterior gives approximate scores with error bars (R3b), and its per-dimension ability answers "which difficulty caused it" (R2).
  - A gate reads the posterior for that stage's dimensions against a threshold (R7). Later dimensions are reported with their uncertainty.
  - The model also says which next world would most reduce uncertainty, which keeps run time low (R4).
  - **Sources:**
    - Measurement layouts (Bayesian triangulation of capabilities from task performance, applied to Animal-AI): https://arxiv.org/abs/2309.11975
    - Animal-AI comparative-cognition battery as a demand-annotated test bank: https://arxiv.org/pdf/1909.07483
  - **Cost:**
    - Build: a demand annotation per world plus a probabilistic model (for example NumPyro), medium.
    - Run time: low per check, because short runs on many small worlds are pooled.
    - Risk: the inferred abilities are only as valid as the demand annotations and the model structure.

## Other titles (not worked out)

- Load-case envelope: a leading difficulty at full level, accompanying ones at ψ-reduced levels, and the envelope over all combinations (EN 1990)
- PAIRED regret adversary trained to propose worlds where an antagonist learner beats the present one
- Test Like You Fly exception list: every way the check differs from a real robot or game is kept as a tracked risk item
- Game-mechanics ontology (Game Ontology Project, BoardGameGeek mechanics) as the derived catalogue for goal 2, one minimal world per mechanic
- VGDL procedurally generated mini-games, each with one mechanic and its own discrete controls, from stage 1 on
- Animal-cognition battery adapted to the learner: detour, object permanence, tool use and delayed reward
- Developmental milestone curves: expected competence at step N, so that falling off the curve is the early warning rather than the endpoint score (child development screening)
- Reusable holdout (Thresholdout) for the check's worlds, so repeated looks leak little and R5 holds statistically
- Rotating sealed worlds: a fresh, never-seen world sample at each gate, as with a private leaderboard
- Stage reordering: stage 1 holds all difficulties at a tiny scale, and later stages only grow scale
- Failure mode and effects analysis (FMEA) or fault tree of the learner: per component, which world property triggers which failure
- Rohrs-style unmodelled-dynamics probe: add fast actuator dynamics or a delay that the learner's model class cannot represent
- Decanalising stress pulses: brief, strong perturbations mid-training reveal fragility hidden by an average score
- Hardness-metric dashboard: diameter, maximum expected hitting cost and mixing time per world, to separate "harder" from "differently hard"
- Type-certification means of compliance: each difficulty is closed by analysis, test, or similarity to an already-passed world
- Exaptation scan: which existing learner parts happen to help on an untried difficulty, measured by ablation on that world
- Sentinel worlds left running continuously at low priority as canaries for regressions between gates
- Learner's own curiosity as the adversary: log the regions where the learner's predictions stay wrong and turn them into check worlds
