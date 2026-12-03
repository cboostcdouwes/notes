# Literature: reward-free exploration from pixels, with goal reaching

Date: 2026-12-03. Web search plus abstracts and proceedings pages. Most numbers come from the authors' own abstracts or summaries. Full tables were not read unless the text says so. "Unverified" marks claims I could not confirm from a primary source.

Parts named by role: **C** code from the screen that keeps what the actions control; **B** belief over the dynamics; **Q** curiosity (epistemic information gain); **G** goal-reaching controller; **M** memory with a frontier; **A** rule for acting without a command.

## 1. Budget arithmetic (my estimates, not from papers)

- A Dreamer-size conv encoder on 64x64 RGB (depth 32, four layers) costs about 15 M multiply-adds, roughly 3e7 FLOPs, forward. Encoding the current frame fits the 1e8 budget. Training it does not fit at batch 16 x 64 every step. Pixel training has to be sparse: a few frames per step, smaller images, or a narrower first layer.
- A latent MLP with 1e5 parameters costs about 2e5 FLOPs forward and 6e5 FLOPs forward plus backward. A 5-member one-step ensemble in latent space costs about 1e6 FLOPs per query. Querying the belief is cheap.
- Dreamer-style imagination (1024 start states x horizon 15, with world model, actor and critic) costs about 2e10-2e11 FLOPs per update even with small (~1M parameter) nets. Updating once every 64-512 steps brings that down to roughly 1e8-1e9 per step. **Imagination fits only with tiny latent nets (~1e5 params), few start states (~64-128) and infrequent updates.**
- MPC by CEM (500 samples x 12 steps x 5 ensemble members x 1e5 params) costs about 6e9 per step, far over budget. Planning has to be amortized into a policy, or limited to about 10 candidates x short horizon, which costs about 1e7.
- Coarse rule: at 1e8 FLOPs per step the agent can afford about 15 sample-updates per step on a 1M-parameter net, or about 150 on a 1e5-parameter net.

## 2. Methods that supply several parts (main candidates)

**LEXA (Latent Explorer Achiever).** Mendonca, Rybkin, Daniilidis, Hafner, Pathak, NeurIPS 2021.
- *What it does:* A Dreamer world model learned from pixels trains two policies in imagination. The explorer maximizes Plan2Explore ensemble disagreement. The achiever reaches goal images and is trained on a learned temporal-distance reward. Goals for the achiever are drawn from the replay buffer.
- *Parts:* C (RSSM latent built on pixel reconstruction, not control-focused), B (ensemble), Q (disagreement), G (achiever), A (explorer). It has no explicit frontier memory.
- *Evidence:* On a 40-task image-goal benchmark across four domains (RoboYoga, kitchen, Bins, Fetch-like), it beat DIAYN, GCSL, SkewFit and Plan2Explore-plus-achiever. It needs about 1e6+ environment steps per domain.
- *Compute:* Full Dreamer imagination for two policies, so well over 1e8 per step at paper sizes (see section 1). It could fit only when shrunk heavily.
- *Noise:* Reconstruction puts pixel noise into the latent. Ensemble disagreement on latent targets resists pure noise only once the noise is unpredictable but learned as variance. Noisy-TV robustness was not tested.
- *Actions:* Continuous actions with a Gaussian policy, up to about 9-D (kitchen). The 16-D map works as-is, since the actor sees the action vector only.
- *Adapting it:* Swap reconstruction for the multistep-inverse code, shrink the nets, and imagine rarely. This is the closest existing match to the full agent.

**PEG (Planning Goals for Exploration).** Hu, Wang, Jayaraman, ICLR 2023. The caller dates it 2023; the venue is ICLR 2023, not NeurIPS.
- *What it does:* On top of a LEXA-style setup, it picks the goal for each "go" phase by sampling candidate goals (MPPI over goal space). Each candidate is scored by the explorer value along the goal-conditioned policy's imagined trajectory toward it. Then it goes to the goal and explores.
- *Parts:* G and M (frontier by planning), plus LEXA's parts.
- *Evidence:* Beat MEGA, Skew-Fit-style, LEXA-style and Go-Explore-style goal choices on point maze, ant maze, walker and 3-block stacking. I could not verify whether any experiment used pixels; most used state observations.
- *Compute:* The goal search adds imagined rollouts per candidate, but only once per episode or "go" phase. Amortized, it is cheap compared with training.
- *Noise:* Inherits its explorer's robustness.
- *Actions:* Continuous.
- *Adapting it:* Goal search over latent codes from memory instead of over raw states. Run it rarely. It gives the "frontier" choice a principled score.

**MUN (World Models for Unconstrained Goal Navigation).** Duan, Mao, Zhu, NeurIPS 2024.
- *What it does:* Trains the world model on transitions between arbitrary pairs of buffer states, including backward and cross-trajectory pairs. Exploration picks key subgoal states. It drops the separate explorer policy and the ensemble.
- *Evidence:* Beat MEGA-G and PEG-G on six manipulation and navigation tasks, as the abstract reports. Numbers not checked.
- *Parts:* G and M, with no Q (no information gain).
- *Fit:* Good for the robot goal, weak for epistemic curiosity. Noise was not tested.

**CE2 (Cluster Edge Exploration).** Duan, Cui, Zhu, NeurIPS 2024.
- *What it does:* Learns a latent space shaped by temporal distance, then clusters it with a GMM. It sends the agent to cluster edges with high exploration potential and explores from there.
- *Evidence:* Beat PEG, MEGA and GC-Dreamer variants on ant maze, cluttered tabletop and hand rotation.
- *Parts:* M (discrete frontier over clusters) and G.
- *Fit:* A ready-made "discrete frontier" for memory. The GMM is cheap.

**TLDR.** Bae, Park, Lee, CoRL 2024 (PMLR 270).
- *What it does:* A temporal-distance-aware representation drives the whole unsupervised goal-conditioned pipeline: farthest-goal selection (Go-Explore), an intrinsic reward for moving temporal distance, and a goal-reaching reward.
- *Evidence:* Better state coverage than METRA, prior unsupervised GCRL and skill methods in six locomotion environments, including pixel-free ant mazes. It is model-free and needs many steps (1e7-scale, unverified).
- *Parts:* C (a metric code rather than a control code), G, M and A.
- *Fit:* Cheap per step since it has no imagination. Not information gain. Data efficiency is the risk.

**Plan2Explore.** Sekar et al., ICML 2020.
- *What it does:* A Dreamer world model plus an ensemble of one-step latent predictors. Their variance is the intrinsic reward, optimized in imagination, so the agent seeks *expected* future novelty. Zero-shot or few-shot task adaptation comes afterward.
- *Parts:* B, Q (variance as an information-gain proxy) and A.
- *Evidence:* State-of-the-art zero-shot on DMControl from pixels in 2020, near supervised Dreamer on several tasks. Also part of URLB (Laskin 2021), where it was strong among knowledge-based methods.
- *Compute:* Same imagination cost as LEXA.
- *Noise:* Disagreement goes to zero on unpredictable transitions once members converge to the mean, so it is more robust than prediction error. Pixel noise still enters through reconstruction.
- *Actions:* Continuous (6-D to 12-D in DMC).

**MAX (Model-Based Active Exploration).** Shyam, Jaśkowski, Gomez, ICML 2019.
- *What it does:* An ensemble of Gaussian dynamics models. The utility is the Jensen-Rényi divergence among members' predictive distributions, which is a proper epistemic information-gain estimate that subtracts aleatoric entropy. It plans to maximize expected utility in a fresh MDP built from the models.
- *Parts:* B and Q, the most principled match for "information gain".
- *Evidence:* Covered a 40-state chain and HalfCheetah and Ant behaviors with far fewer steps than reactive methods. It used state observations.
- *Compute:* Re-solving the exploration MDP each episode is heavy. Policy training in the model is offline relative to the environment step.
- *Noise:* Designed to ignore stochastic transitions. This is its key strength.
- *Adapting it:* Use the JRD or variance-minus-aleatoric utility as the Q score on top of the latent ensemble.

**OPAX.** Sukhija, Treven, Sancaktar, Blaes, Coros, Krause, NeurIPS 2023.
- *What it does:* Optimistic planning that maximizes the information gain of the trajectory about the dynamics (sum of log epistemic std over steps), with optimism over plausible models. Theory guarantees for GPs: epistemic uncertainty goes to zero. The learned model then plans zero-shot to downstream goals.
- *Parts:* B, Q, A, and G through zero-shot MPC on the model.
- *Evidence:* Simulated robots with 2-58-D state. Good zero-shot planning versus CEE-US and disagreement baselines. Uses states, not pixels.
- *Compute:* MPC with hallucinated controls (the action space is augmented by the state dimension) is heavy per step, well over 1e8 at paper settings.
- *Fit:* The right objective, the wrong cost. Borrow the reward (sum of log epistemic std) and train a cheap policy on it.

**MaxInfoRL.** Sukhija, Coros, Krause, Abbeel, Sferrazza, ICLR 2025.
- *What it does:* Adds an ensemble information-gain bonus to Boltzmann or max-entropy exploration (SAC, REDQ, DrQ, DrQv2), with an automatically tuned weight between the extrinsic reward and the information gain.
- *Evidence:* Gains on hard DMC, including humanoid from pixels via DrQv2. Sublinear regret in bandits. Model-free, so it is cheap.
- *Fit:* A cheap way to get information gain into a model-free actor. Its 21-D humanoid actions are close to our 16-D.

**CEE-US.** Sancaktar, Blaes, Martius, NeurIPS 2022.
- *What it does:* An ensemble of GNN world models. Disagreement is the curiosity score, planned with an improved CEM. After free play it plans zero-shot for stacking, pick-and-place and throwing.
- *Fit:* Direct evidence that "epistemic free play leads to zero-shot goal control" works. It needs object-factored states, not pixels, and CEM is over budget.

**Latent Go-Explore (LGE).** Gallouédec, Dellandréa, ICML 2023.
- *What it does:* Learns a latent (inverse, forward or VQ-VAE) and estimates density over visited latents. It chooses low-density goals, goes there with a goal-conditioned policy, and explores randomly.
- *Evidence:* Beat Go-Explore, RND, ICM and Skew-Fit on pure exploration in mazes, robot arm and Montezuma's Revenge.
- *Parts:* C, M (continuous frontier by density) and G.
- *Compute:* Small. The density estimate is a KDE or kNN over a subsample.
- *Noise:* Depends on the code. With an inverse-dynamics code, noise is ignored by construction.
- *Fit:* The cheapest full "memory + frontier + go" baseline, and it already supports an inverse-model latent.

**Go-Explore.** Ecoffet et al., Nature 2021.
- *What it does:* An archive of cells. Return to a promising cell by restore or by a goal policy, then explore.
- *Fit:* The "restore" mode breaks our no-reset rule. The policy-based return variant is fine. Hand-made cells are not allowed, so it reduces to LGE, CE2 or TLDR.

**MEGA.** Pitis et al., ICML 2020. **Skew-Fit.** Pong et al., ICML 2020.
- *What they do:* Both pick goals at low density of achieved goals: MEGA uses a KDE minimum on the frontier, Skew-Fit skews a VAE's density toward uniform.
- *Evidence:* MEGA beat Skew-Fit and others on mazes and FetchStack. Skew-Fit handled pixel goals for a real door.
- *Fit:* Cheap M+G. A density frontier, not information gain.

**Director.** Hafner et al., NeurIPS 2022.
- *What it does:* A manager picks discrete latent goals (VQ codes) in a Dreamer model. A worker reaches them. It explores with a novelty bonus.
- *Parts:* G, M (discrete goal codes) and A.
- *Fit:* Pixel-based, with a discrete goal space that fits "discrete frontier". Dreamer-scale cost.

## 3. Curiosity scores (Q) and episodic bonuses

| Method | Score | Evidence | Noise | Cost per step |
|---|---|---|---|---|
| Disagreement (Pathak, Gandhi, Gupta, ICML 2019) | ensemble variance, differentiable through policy | real robot arm, Unity noisy-TV: ignored the TV | robust once members agree on the mean | K one-step heads, cheap |
| RND (Burda et al., ICLR 2019) | error predicting a fixed random net | Montezuma breakthrough | robust to stochastic transitions but not to novel-looking noise frames; pixel noise looks novel forever | one small net, cheap |
| NovelD (Zhang et al., NeurIPS 2021) | RND novelty difference across a transition | MiniGrid, NetHack | fails with Gaussian state noise (per ETD) | cheap |
| E3B (Henaff et al., NeurIPS 2022) | elliptical bonus in an inverse-dynamics embedding, episodic | MiniHack, Habitat: beat RND/NovelD/RIDE | inverse code drops noise, so robust | d x d inverse matrix, Sherman-Morrison update, about 1e4-1e5 |
| Episodic curiosity (Savinov et al., ICLR 2019) | reachability network vs episodic memory | VizDoom, DMLab with a noisy TV | built to resist noisy TV | memory comparisons, cheap |
| ETD (Jiang et al., ICLR 2025) | episodic temporal distance via contrastive learning | MiniGrid, Crafter, MiniWorld: beat E3B/NovelD | robust, tested with Gaussian noise | cheap |
| APT (Liu & Abbeel, NeurIPS 2021) | particle kNN entropy in a contrastive latent | URLB pixels | depends on the latent | kNN over a batch, cheap |
| BYOL-Explore (Guo et al., NeurIPS 2022) | latent prediction error of a self-predictive model | superhuman on DM-Hard-8, Atari hard games | **not** robust to noise | multi-step open-loop latent prediction, moderate |
| BYOL-Hindsight (Jarrett et al., ICML 2023) | BYOL-Explore conditioned on a hindsight noise code | Montezuma with sticky actions: state of the art | robust by design | about 2x BYOL-Explore |
| AMA (Mavor-Parker et al., ICML 2022) | error minus predicted aleatoric variance | noisy MiniGrid, Atari | robust | one net with a variance head |
| LPM (Hou, An, Du, arXiv 2025; listed at ICLR 2026, acceptance unverified) | learning progress of the dynamics model | noisy MNIST, 3D maze, Atari | robust by design | two model snapshots |
| DEIR (Wan et al., IJCAI 2023) | discriminative, conditioned on observation novelty | MiniGrid, ProcGen | partially robust | cheap |
| RLE (Mahankali et al., ICML 2024) | random latent goal z, reward phi(s)·z | Atari, IsaacGym: average gain | neutral | nearly free |
| CIG (Joseph et al., arXiv May 2026, unreviewed) | log-det over an ensemble disagreement kernel, per step via Cholesky, conditions on buffer and rollout prefix | MiniGrid, OGBench, matches or beats priors | claims robustness to stochastic distractors | ensemble plus a small Cholesky, moderate |

Context (2026): Keller, Kutscher, Pitkow, Nayebi, "Building World Models from Intrinsic Motivation" (arXiv Nov 2026, unreviewed). They compared 24 intrinsic objectives inside one model-based framework, judged by how well the world model transfers. Curiosity plus reconstruction was strongest in aggregate. Combining episodic and lifelong novelty was best on compositional vision tasks. This supports pairing a lifelong epistemic score (B and Q) with an episodic one (M).

## 4. Code from the screen (C) and belief (B)

- **AC-State.** Lamb et al., TMLR 2023. A multistep inverse model plus a bottleneck recovers the control-endogenous latent and drops exogenous distractors. It was shown on a robot arm with visual distractors, a maze with other agents, and Matterport. Planning to explore on its discrete latent reached the whole maze where random action failed.
- **Caveat: "Multistep Inverse Is Not All You Need"** (Levine, Stone, Zhang, RLC 2024). With periodic dynamics or badly chosen time gaps, multistep inverse can merge distinct states. Fix: add a latent forward-dynamics loss. **This matters for our first try.**
- **E3B and LGE** both use inverse-dynamics embeddings successfully, which is indirect support for C.
- **Epinet** (Osband et al., NeurIPS 2023; Thompson-sampling follow-up, UAI 2023). A small add-on net gives joint epistemic uncertainty that matches large ensembles at a fraction of the compute. The authors note it is less robust to problem scale and sensitive to the prior scale. It is a candidate alternative to a K-ensemble for B, used for its variance or its Thompson samples.

## 5. High-dimensional continuous actions through an unknown map

- No paper found addresses an unknown smooth map from a 16-D vector onto controls with thresholded discrete outputs.
- **DEP-RL** (Schumacher et al., ICLR 2023). In overactuated systems (musculoskeletal, 50+ muscles), uncorrelated Gaussian noise covers states poorly. Correlated exploration across time and actuators is needed. Its DEP controller reached coverage within seconds of simulated time.
- **Synergy and latent-action work** learns a low-dimensional action latent for exploring. One such paper is in AAAI; I could not verify its year or authors.
- **IMGEP line** (Baranes & Oudeyer 2013; Laversanne-Finot et al. 2018). Sampling goals in outcome space is much more efficient than random sampling in redundant actuator space.
- **Implication:** Exploration should come from goals or plans in the code space (G drives A), not from per-step action noise in 16-D. For the discrete thresholds, temporally correlated noise (DEP-RL, or pink noise from Eberhard et al., ICLR 2023) helps cross thresholds and hold them.

## 6. Ranking for this project

Criteria: fills the most roles; can fit 1e8 FLOPs per step; robust to pixel noise; works from pixels online with no resets; serves both coverage AUC and later goal commands.

1. **LEXA + PEG goal choice, on an inverse-dynamics code, with a MAX-style epistemic score.**
   - *Why first:* It is the only family with evidence for both halves, exploration and then goal reaching, from pixels. PEG gives the frontier a value-based score. Swapping in the C code and the MAX or JRD utility fixes its noise weakness.
   - *Risk:* Imagination cost.
   - *Cheapest first test:* On one maze bed, with a tiny latent ensemble (5 x 1e5 params) and an imagined horizon of 10 from 64 starts every 64 steps, measure coverage AUC against random. Log FLOPs per step.
2. **Latent Go-Explore with an E3B or ETD episodic bonus.**
   - *Why:* It is cheap end to end with no imagination. It already supports an inverse-model latent. The density frontier covers M, goal-conditioned return covers G, and the episodic bonus covers A. Robust to noise through the code.
   - *Gap:* No belief, so no information gain, and the robot goal relies on a model-free goal policy.
   - *Cheapest first test:* Freeze a multistep-inverse code. Run kNN-density goal selection plus random exploration from the reached goal. Compare coverage AUC with and without a pixel-noise distractor.
3. **MaxInfoRL-style bonus (ensemble information gain) inside a model-free actor.**
   - *Why:* It is the cheapest true information-gain signal, with pixel evidence (DrQv2 humanoid, 21-D actions). It fits the budget easily.
   - *Cheapest first test:* Add the ensemble-variance-minus-aleatoric bonus to the existing actor. Compare coverage AUC against the RND bonus on a bed with a noisy-TV patch.
4. **CE2 or TLDR (temporal-distance code with an edge or farthest-goal frontier).**
   - *Why:* They give the strongest recent coverage results for unsupervised goal-conditioned RL. The temporal-distance metric doubles as the goal-reaching reward and is noise-robust (ETD evidence).
   - *Risk:* Data hunger. Distances are policy-dependent.
   - *Cheapest first test:* Train a contrastive temporal-distance head beside the inverse code. Use cluster edges (GMM on 1e4 buffered codes) as goals. Compare coverage AUC with LGE's density frontier on the same bed.
5. **OPAX objective (trajectory sum of log epistemic std) with amortized planning.**
   - *Why:* It is the principled target for "learn the dynamics, then command goals", with guarantees and zero-shot goal evidence (also CEE-US).
   - *Cost:* MPC must be replaced by a learned policy.
   - *Cheapest first test:* On a low-D state bed, before pixels, compare OPAX's reward with plain disagreement on dynamics error at fixed steps and on zero-shot goal success. This checks whether optimism earns its cost.

**Watch list:**
- CIG (May 2026): a log-det conditional information gain, with distractor robustness claimed. Read the full paper if the ensemble is adopted.
- LPM (learning progress, ICLR 2026 listing): an alternative noise-robust Q.
- Epinet as a cheaper B.
- Levine et al. 2024: add a forward loss if the inverse code merges states.

**Not recommended as the core:**
- BYOL-Explore and RND alone: fooled by pixel noise.
- Go-Explore with restore: breaks the no-reset rule.
- Skew-Fit: VAE density on raw pixels, noise-sensitive.
- METRA and HILP: strong coverage, but large data needs and model-free skill training at about 1e7+ steps (unverified for our budget).

## 7. Unverified or not checked

- Whether PEG ran any pixel experiments.
- TLDR's step counts.
- LPM's ICLR 2026 acceptance (seen only on a third-party listing).
- CIG and Keller et al. 2026 (abstracts only, unreviewed).
- The synergy-actions AAAI paper's identity.
- All compute figures in sections 1 and 6 are my own estimates, not measurements.
