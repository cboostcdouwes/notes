# Later-stage difficulties check: options from assessment science (round 1)

Lens: psychometrics and item response theory, comparative cognition, developmental assessment, staged clinical trials, pilot certification, ecological and medical screening. Options are not ranked.

## Reformulations

**In the lens's own terms.** The furthest fields that serve the same purpose:

- **Psychometrics: construct underrepresentation and predictive validity.** The construct is "learns to reach goals and cover any robot or any single-player game from scratch". Stage 1's worlds are a test form that samples only part of that construct. The question is which parts of the construct the form leaves out. The question is also whether passing the form predicts passing later forms, or only shows that the learner was taught to the test.
- **Clinical trials: surrogate endpoint validation.** The stage-1 score is a surrogate for the true endpoint (goals 1 and 2). Prentice's question applies: does the surrogate capture the effect on the true endpoint, or can a change improve the surrogate while leaving the endpoint unchanged or harming it?
- **Comparative cognition: the Clever Hans problem and Morgan's canon.** Did the subject pass through the ability we credit it with, or through a low-level cue that the test happens to contain? The field's answer is control conditions and transfer tests that remove the cue.
- **Aviation: competency-based training and "equivalency of malfunctions" (malfunction clustering).** No one can train or check every failure an aircraft can have. Failures are therefore rated on shared characteristics and grouped, and one representative per group is checked. Scenarios are varied so that crews do not learn the checks.
- **Medicine and ecology: screening for a latent condition.** A provocation or challenge test (exercise stress test, methacholine challenge) applies a load to reveal a weakness that ordinary life has not yet exposed. Ecology reads early-warning indicators before a regime shift.

**Wider.** How can one estimate a system's generality over an open-ended population of future environments from a small, biased sample of present ones? This is the subject of domain-sampling and generalizability theory.

**Narrower.** For each difficulty already named, at what intensity does the present learner break, alone and in pairs? How does that breaking point move from one version of the learner to the next?

**Inverted (what if the need went away?).**
- (a) The learner is built so that each class of difficulty provably cannot matter, for example through invariance to a reparametrisation of observations or actions. A check would then confirm only the proof's assumptions.
- (b) Stage 1 is redesigned so that its gate world already holds every difficulty, and no later stage can add one.
- (c) Later-stage failures are made cheap to discover and to undo, as in post-market surveillance: changes stay reversible and each failure is traced back after the fact, so nothing has to be predicted in advance.

## Worked-out options

C1. Difficulty equivalency clustering: rate the open list of robot and game difficulties on a few shared characteristics, group them, and check one rotating representative per group (aviation EBT "equivalency of malfunctions").
    - **What it is for this learner.** Collect candidate difficulties from goals 1 and 2: any robot, any single-player game, beyond the written stages. Examples are momentum, contact, objects that move, discrete actions, partial view, long delays, irreversible states, other agents, inventory and keys, pixels, and drift in the robot's own body. Rate each candidate 0 to 5 on a few characteristics, such as:
        - breaks identifiability of state from observation
        - breaks reversibility
        - breaks determinism
        - breaks stationarity
        - breaks symmetry of actions (some motions impossible)
        - lengthens the delay from action to effect
        - widens the state beyond a small map

      Candidates that share a profile form a cluster. Each cluster gets one or more small worlds as its representative. Each check rotates which representative is used, so the learner's settings never fit one world. Rating twice (Delphi) and setting a threshold for "characteristic present" is the EASA procedure. Raters can be the owner, notes on robot and game surveys, or several independent agents.
    - **Serves.** R1b: the open list becomes a finite set of clusters, and a new difficulty either joins a cluster or opens a new one. R2 at cluster level. R5 through the rotation.
    - **Source.**
        - EASA GM4 ORO.FC.231(f)(2), Evidence-based training (equivalency of malfunctions, Delphi rating on five characteristics): https://regulatorylibrary.caa.co.uk/965-2012/Content/GM/GM4%20ORO.FC.231%20f%202%20Evidence-based%20training.htm
        - SKYbrary, Evidence-based training: https://skybrary.aero/articles/evidence-based-training-ebt
    - **Cost.**
        - Build: mostly desk work, about a day or two of rating. One small world per cluster; the stage-1 worlds already cover several clusters.
        - Run: one short run per cluster per check.
        - The risk lies in the characteristic list itself. A difficulty that no characteristic captures is missed.

C2. Q-matrix diagnosis: tag each check world with the difficulties it holds and fit a mastery profile per difficulty, so that failures in mixed worlds are attributed to a cause (cognitive diagnostic models, measurement layouts).
    - **What it is for this learner.** Keep a matrix of worlds × difficulties (the Q-matrix), with 1 where a world holds a difficulty. Single-difficulty worlds and mixed worlds both enter. Each check run gives a pass or fail, or a graded score, per world. A diagnostic model infers which difficulties the learner masters, with uncertainty:
        - DINA: every difficulty a world holds must be mastered to pass it, so the model is non-compensatory.
        - G-DINA: adds interaction terms. These terms are where "fails only together" shows up.

      Burden and Hernández-Orallo's measurement layouts generalise this from binary tags to graded demand levels (noise scale, turning radius, wind strength). They infer a capability level per dimension by Bayesian inference in PyMC, and they have applied it to Animal-AI Olympics agents. The output is a per-difficulty profile that predicts performance on worlds never run.
    - **Serves.** R2 directly. "Together" through the interaction terms. R3b: graded scores can rest on an approximate cost. R4: mixed worlds share runs, so fewer runs are needed than one per difficulty and pair.
    - **Source.**
        - Q-matrix and diagnostic models review: https://pmc.ncbi.nlm.nih.gov/articles/PMC5965638
        - Burden et al., "Inferring Capabilities from Task Performance with Bayesian Triangulation": https://arxiv.org/abs/2309.11975
    - **Cost.**
        - Build: a tag table plus a small PyMC or closed-form model, about a few days.
        - Run: no extra runs; the model works on runs already made.
        - Identification needs some single-difficulty worlds. A wrong Q-matrix biases every result.

C3. Generative world templates with sealed forms: each difficulty is a template whose "radicals" (the difficulty's dials) and "incidentals" (layout, seed, scale, appearance) are drawn fresh for each check, and the check forms are never seen while developing (automatic item generation; the Animal-AI hidden testbed).
    - **What it is for this learner.** Each difficulty is written once as an item model, a world generator with two kinds of parameters:
        - **Radicals** set its difficulty level: noise variance, turning radius, wind strength, passage direction.
        - **Incidentals** change only the surface: maze layout, where the difficulty sits, scale, observation coordinates, action encoding (continuous or discrete).

      Development uses one family of seeds. The check draws from a disjoint, sealed family, and a check result never feeds back into a setting. Animal-AI's 900-task testbed was withheld from entrants for this reason. Isomorphs (same radicals) estimate measurement noise, while variants (different radicals) estimate the slope against difficulty. Varying incidentals across embodiments covers R1b's "own controls, discrete ones included".
    - **Serves.** R5 by construction. R1b by varying embodiment through incidentals. Fresh forms at every gate, so the learner cannot learn a fixed list.
    - **Source.**
        - Automatic item generation (radicals and incidentals, isomorphs and variants): https://en.wikipedia.org/wiki/Automatic_item_generation
        - Blum and Holling 2018: https://www.frontiersin.org/articles/10.3389/fpsyg.2018.01286
        - Crosby et al., Animal-AI testbed: https://arxiv.org/abs/1909.07483
    - **Cost.**
        - Build: one generator per difficulty, a moderate cost. Stage-1 worlds may already be partly parametrised.
        - Run: unchanged.
        - Requires the discipline that the sealed seeds are never looked at while tuning.

C4. Break-point titration: for each difficulty dial, search for the intensity at which the learner stops reaching goals (the "maximum tolerated dose") and track that threshold across learner versions as the early-warning signal (continual reassessment method, dose escalation).
    - **What it is for this learner.** Treat each difficulty as a dose: wind strength, noise scale, turning radius, share of random steps, delay length. Start low. After each short run, a Bayesian working model of P(fail | dose) chooses the next dose near the target failure rate, as in CRM. The result per difficulty is a threshold with an interval, not a pass or fail.
        - Early warning: a threshold that falls between versions of the learner.
        - Gate: the threshold must exceed the level that the stage's own worlds use.
        - Later stages: only report the threshold.
        - Pairs: titrate along a diagonal (both doses rising together) and compare with the single-dose thresholds. Isobologram reasoning from drug-combination studies reads that comparison.
    - **Serves.**
        - R4: few runs, because each one is placed where it is most informative.
        - R6: a continuous trend suits an early warning.
        - R7: pass at the stage's own level, report beyond it.
        - R2 for single dials.
    - **Source.**
        - O'Quigley and Conaway, "Continual Reassessment and Related Dose-Finding Designs": https://arxiv.org/abs/1011.6251
        - Iasonos et al., comparison with 3+3: https://pmc.ncbi.nlm.nih.gov/articles/PMC2637378
    - **Cost.**
        - Build: each difficulty needs a continuous dial, and the stage-1 worlds have several. The search itself is about 50 lines of code.
        - Run: about 6 to 15 short runs per dial.
        - Does not apply to difficulties with no natural dial, such as discrete actions or pixels.

C5. Fractional-factorial screening of combinations: treat each difficulty as an on/off factor and run a resolution-IV or resolution-V fraction of all combinations, which estimates main effects and two-way interactions in a small number of runs (MOST screening experiments).
    - **What it is for this learner.** With k difficulties there are 2^k combined worlds. A 2^(k−p) fractional design picks a balanced subset; for example, 16 worlds for 8 factors at resolution IV. Main effects stay free of two-way confounding, so the screen shows:
        - which difficulty hurts on its own
        - which pairs hurt only together (beyond the sum of their single effects)

      Collins's MOST uses this to screen many intervention components with few participants. Covering arrays from software testing are a cheaper variant that guarantees every pair appears, without estimating effects.
    - **Serves.** The "together" part of R1b at low run cost (R4). R2 at factor and pair level. Higher-order interactions stay confounded, so the design is only an approximation.
    - **Source.**
        - Overview of MOST (factorial and fractional-factorial optimisation): https://cadio.org/intervention-optimization/overview-of-most
        - JMP, screening designs: https://www.jmp.com/en/statistics-knowledge-portal/design-of-experiments/screening-designs
    - **Cost.**
        - Build: a world builder that can switch each difficulty on or off in one world, which is the main cost.
        - Run: 8 to 32 runs per check. The design table comes from a standard library such as pyDOE.

C6. Shortcut controls and provocation worlds: for each stage-1 pass, run a control world that removes the cue the stage-1 solution might depend on. Also run a provocation world that loads the latent weakness the stage-1 world never stresses (Clever Hans controls; medical challenge tests).
    - **What it is for this learner.** For each stage-1 world, list the shortcuts a learner could use that a later stage removes. Examples:
        - observation coordinates that equal true position
        - a map small enough to enumerate
        - reversibility everywhere
        - goal observations that share coordinates with the state
        - noise that is Gaussian and stationary

      Each shortcut gets a control world that is the same task with the shortcut gone: scramble or rotate the observation, enlarge the map, make one region irreversible, use non-Gaussian or drifting noise. Each latent weakness gets a provocation world that applies more load than ordinary training would, like a stress test, such as long delays or a much larger state. A pass that collapses under its control is the early warning, and the control names the cause.
    - **Serves.** The stated reason for R1b: methods that do not survive later stages. R2 by design, since each control removes one cue. Cheap, because each control reuses an existing world.
    - **Source.**
        - Samhita and Gross, "The Clever Hans phenomenon revisited": https://pmc.ncbi.nlm.nih.gov/articles/PMC3448072
        - "Bringing comparative cognition to computers": https://arxiv.org/abs/2503.02882
        - Provocation tests: https://taylorandfrancis.com/knowledge/Medicine_and_healthcare/Medical_statistics_%26_computing/Provocation_test
    - **Cost.**
        - Build: most of the effort goes into listing the shortcuts, which is analysis rather than code. Each control is a wrapper around an existing world.
        - Run: one run per control.
        - Covers only the shortcuts someone thinks of.

C7. Graded prompting: when the learner fails a difficulty, give it a ladder of help and record how much help it needed to succeed. The level of help, not the failure itself, is the score (dynamic assessment, test-teach-retest).
    - **What it is for this learner.** For each difficulty, define a ladder of help, from most help to least. For the noisy coordinate:
        - true position given
        - noise halved
        - noise known to the learner
        - no help

      For the car: sideways motion allowed with a penalty, then a wider turning circle, then none. For discrete controls: a continuous embedding of the actions given, then not. Record the lowest rung at which the learner still reaches its goals within the step budget, or the gain from a short pre-exposure (test, train, retest).
        - The score separates "almost handles it" from "has no mechanism for it", which a pass or fail cannot.
        - The step at which the learner first succeeds also shows how fast it adapts. That suits a learner that trains from scratch, where learning speed is the ability being measured.
    - **Serves.** R6 early warning: the rung needed falls over time before the learner passes outright. R2: the rung that rescues the learner names the missing piece. R3b.
    - **Source.**
        - Dörfler, Golke and Artelt, "Dynamic assessment and its potential for the assessment of reading competence": https://www.uni-bamberg.de/fileadmin/bildungsforschung/Publikationen/Artelt/Doerfler_Golke_Artelt_Dynamic_Assessment.pdf
        - Leiden dynamic-testing work (gain scores and hints): https://scholarlypublications.universiteitleiden.nl/access/item%3A2967839/view
    - **Cost.**
        - Build: each difficulty needs a few help rungs, which are often a dial already present.
        - Run: a ladder of runs per failing difficulty. A binary search over rungs keeps it to about 3.

C8. Embedded threat audit: scatter difficulty events into the learner's ordinary training worlds and score from the logs how it handled each one, so no separate check runs are needed (LOSA threat and error management; stealth assessment by evidence-centred design).
    - **What it is for this learner.** During normal development runs, the world occasionally and randomly injects a threat from the difficulty catalogue. Examples are a noisy patch, a one-way door, a gust, a short delay, a swap of control mapping, or a stretch where observations are hidden. Each threat is logged with its type and time. An evidence model reads the run's existing records:
        - Did goal reaching or coverage recover?
        - How long did recovery take?
        - Did the learner avoid the region afterwards?

      The result is a score per threat type, accumulated across all runs. LOSA works the same way: observers record which threats occur during normal flights and how crews manage them. Stealth assessment scores competencies from game logs in the same way, without interrupting play.
    - **Serves.**
        - R4: close to zero extra run time.
        - R6: an early warning that is always on.
        - R2: each event is tagged.
    - **Tensions.**
        - Injected threats change the training distribution, so a version without injection is needed for clean comparisons. Injecting only into a held-out share of episodes or worlds helps.
        - R5 needs care: the threat log must not be used to choose settings.
    - **Source.**
        - SKYbrary, Line Operations Safety Audit: https://skybrary.aero/articles/line-operations-safety-audit-losa
        - FAA AC 120-90: https://www.faa.gov/documentlibrary/media/advisory_circular/ac_120-90.pdf
        - Shute and Rahimi, stealth assessment with ECD: https://myweb.fsu.edu/vshute/pdf/saecdpreprint.pdf
    - **Cost.**
        - Build: an injection hook in the world and an event tag in the run records, a moderate cost.
        - Run: almost none.
        - Each run sees few events, so a reliable score takes many runs.

## Other titles

- Test blueprint (table of specifications): a grid of difficulties × goal kinds (reach, coverage) × stage, with a required count of check worlds per cell. https://pubmed.ncbi.nlm.nih.gov/31017518/
- Surrogate validation ladder: across many learner versions and ablations, estimate whether stage-1 scores predict later-stage scores (trial-level surrogacy), and trust only proxies that pass. https://pmc.ncbi.nlm.nih.gov/articles/PMC8220876
- Platform trial with a shared control: a permanent check harness where difficulty "arms" are added and dropped over time against one frozen reference learner. https://pmc.ncbi.nlm.nih.gov/articles/PMC6751792
- Multitrait-multimethod matrix: measure each difficulty through two embodiments (continuous point mass vs discrete grid game; state vs pixels) to separate the difficulty's effect from the embodiment's. https://en.wikipedia.org/wiki/Multitrait-multimethod_matrix
- SPRT mastery gate: run check worlds one at a time until a pass or fail decision is certain, with an indifference band around the cut score. https://en.wikipedia.org/wiki/Computerized_classification_test
- Developmental screening zones: per difficulty, pass / monitor / refer bands set against the step count ("age") at which a reference learner manages it. These map onto R7's pass for this stage and report for later stages. https://agesandstages.com/wp-content/uploads/2018/07/Setting-Guidelines-for-Referrals.pdf
- Adaptive testing with shadow tests: choose each next check world for the most information under blueprint coverage constraints. https://ris.utwente.nl/ws/files/5153873/RR_02-06.pdf
- Item exposure control: limit how often the researcher sees any one check world's result, as a guard against tuning to it. (same source as above)
- IRT calibration of worlds: run many learner variants to estimate each world's difficulty and discrimination, then keep only the discriminating worlds.
- Cross-species reference battery: run the same worlds with anchor agents (random walk, oracle planner, a standard GCRL baseline) so that scores have fixed reference points (Primate Cognition Test Battery). https://pmc.ncbi.nlm.nih.gov/articles/PMC3317657
- Critical-slowing-down indicators: watch the learner's internal signals (recovery time after a perturbation, variance of its value estimates) rise as a difficulty dial increases, before visible failure. https://pmc.ncbi.nlm.nih.gov/articles/PMC6093161
- Sentinel world (canary): one cheap, deliberately fragile world chosen because it fails first whenever any assumption breaks. https://www.ncbi.nlm.nih.gov/pmc/articles/PMC7481725/
- Recurrent checkride: rotating scenarios on a fixed calendar, separate from the gates.
- Construct map or learning progression: an ordered ladder of levels within each difficulty with an expected order of mastery. A learner that skips levels signals a shortcut.
- Physical / social split: a top-level division of difficulties into world mechanics vs other agents, as in the primate battery's domains, as a coverage check on the catalogue.
- Inverted, invariance by construction: prove the learner's updates invariant to a class of difficulty (reparametrised observations, relabelled actions) and test only the proof's assumptions.
- Inverted, all difficulties in stage 1's gate world: reorder the stages so that nothing later can add a difficulty.
- Inverted, post-market surveillance: predict nothing, keep every change reversible, and trace later-stage failures back to the commit that caused them.
