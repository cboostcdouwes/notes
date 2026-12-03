# Design note: an explorer and an achiever trained in imagination (LEXA with PEG's goals), for stage 2

Draft of 2026-12-03, from the literature survey (`scratch-2026-12-03/literature.md`, ranking item 1). Not built.
It is the first literature method for `APPROACH.md`'s stage 2 that fills every part at once, and the only family
with evidence for both halves the project wants: exploring without reward, then reaching commanded goals (goal 1).

## The method, as published

- **LEXA** (Mendonca et al., NeurIPS 2021): a Dreamer world model learned from pixels trains two policies in
  imagination. The *explorer* maximises Plan2Explore's ensemble disagreement; the *achiever* reaches goal images,
  trained on a learned temporal-distance reward. Goals for the achiever are drawn from the replay buffer. About 10^6
  environment steps per domain; continuous actions up to about 9-D.
- **PEG** (Hu et al., ICLR 2023): on top of LEXA, the goal of each "go" phase is chosen by sampling candidate goals
  and scoring each by the explorer's value along the achiever's imagined path to it; then go, then explore. Beat
  MEGA, Skew-Fit-style, LEXA-style and Go-Explore-style goal choices (mostly state observations).

## Mapped onto `APPROACH.md`'s parts

| Part | Here | Change from the paper |
|---|---|---|
| 2 Code | the multi-step inverse code with its forward head (the landmark agent's, `coverage_learned.py`) | in place of the RSSM's pixel reconstruction, which keeps screen noise (findings 520–522 show the noise costs most where the code keeps it) |
| 3 Belief | an ensemble of 5 one-step latent densities on the code, about 10^5 parameters each | as Plan2Explore, smaller |
| 4 Curiosity | the ensemble's information gain (variance beyond the heads' own spread, or MAX's Jensen-Rényi divergence) | in place of plain disagreement, so random but known outcomes stop pulling |
| 5 Controller | the achiever: a goal-conditioned actor trained in imagination on a temporal-distance reward | stage 1's learner (item 0a) is the alternative; both are tried, one at a time |
| 6 Memory | the replay buffer's codes; PEG samples candidate goals from it | — |
| 7 Acting | PEG: choose a goal by the explorer's imagined value along the achiever's path; go; then the explorer for the rest of the stretch | stretches as *The learner*'s first form |

The 16-D action map needs nothing special: both actors output the action vector and never see the world's controls.

## The budget

The hard limit is about 1 ms of wall-clock per environment step, acting and learning together (owner, 2026-12-03);
the 10^8 operations below are a guide. Imagination updates every 64 steps must then be split across steps or run
asynchronously, since one update at once would take far more than 1 ms; the time per step is measured, worst
step included.

Asynchronous form (owner, 2026-12-03: "Imagined rollouts could potentially be done async just like A-3PO"): the
acting path (encode, actor, store) runs within 1 ms; the learner (code, belief, imagination, actor-critic) runs
beside it and the actor takes its newest parameters when they are ready. Learning's throughput, in updates per
environment step, then sets how much it learns per step. What the acting path uses was made by slightly older
parameters; A-3PO (Li, Wu, Shen, arXiv 2512.06547, RLJ 2026) corrects that staleness cheaply for PPO-style updates
on stale rollouts, with the proximal anchor interpolated between the behaviour and current policies. Dreamer-style
actors trained by backpropagating through imagination need less of it, since imagination uses the learner's current
parameters; the staleness left is in the experience the world model trains on.


From the survey's arithmetic (estimates): a 10^5-parameter latent net costs about 6 × 10^5 per forward-backward
sample. Imagination at paper sizes costs 2 × 10^10 to 2 × 10^11 per update, so it fits only shrunk:

- latent nets of about 10^5 parameters (actor, critic, ensemble heads), the code at the cheap setting (width 16,
  batch 32, one gradient step; finding 523);
- imagination from 64 start states, horizon 10, every 64 steps: about 64 × 10 × (5 heads + actor + critic) × 6 × 10^5
  ≈ 2.7 × 10^9 per update, 4 × 10^7 per environment step;
- PEG's goal search once per stretch of 50: 16 candidates × horizon 10 × 2 × 10^5 ≈ 3 × 10^7, under 10^6 per step.

Total about 10^8 per step with the code's training (8 × 10^8 at the default setting, about 300 times less at the
cheap one). Counted with `decoder_operations.py`'s method before any claim.

## Owner's requirements (2026-12-03)

- **Commanded means purely goal-oriented.** When commanded, the agent acts only toward the goal. The achiever is
  trained on the goal reward alone, with no exploration bonus mixed in, even one that is switched off at command
  time. Owner: "I'm not sure exploring while reaching a goal wouldn't have some residual impact while the reward is
  off." Explorer and achiever stay separate policies, as in LEXA.
- **The rate of the acting path is open.** A hierarchy is allowed: a slow agent picks subgoals, and a fast,
  learned, goal-conditioned policy closes the fastest loop and reaches them. The fast policy is learned like the rest
  and assumes nothing about the controls.

## Combinations to try (owner: "good experiments")

1. One temporal-distance code (CE2/TLDR) as the code, the achiever's reward and the memory's metric.
2. Goal choice swapped on one agent: the most informative landmark, LGE's low-density goal, PEG's explorer value
   along the achiever's imagined path.
3. The steering controller collects data while the achiever trains asynchronously; hand over once the achiever
   reaches more goals.
4. The ensemble's disagreement also steers the achiever away from paths the heads disagree on.
5. Hierarchy: a slow goal chooser over a fast learned goal-conditioned policy (Director-style), if the best agent
   does not fit the fastest loop.

## Build order (each a commit, each checked before the next)

1. The ensemble and its information gain on the learned code, greedy acting (no imagination). This is item 0b's
   agent moved from the oracle code to the learned one; it reuses 0b's code.
2. The explorer actor trained in imagination on the information gain, replacing greedy acting. Check: does
   imagining 10 steps cover faster than the greedy one-step score, on tree-10 (the branching bed where one-step
   scores fail)?
3. The achiever: goal-conditioned actor in imagination, temporal-distance reward. Check: share of replay goals
   reached and shortfall, against stage 1's learner on the same code (item 0a).
4. PEG's goal choice and the stretch rule; the whole agent against the landmark agent and Latent Go-Explore.

## First test

On tree-10 with the plain screen, through the 16-D map, one seed: step 1 against the landmark agent and random, at
the cheap code setting; predicted: above random (0.36 before the map), below the landmark agent's oracle (0.82).
Then the sprite screen.

## Risks

- **Imagination on a moving code:** the code trains every step, so imagined rollouts start from codes the models
  learned on older codes. LEXA trains everything jointly; here the belief learns against a slowly updated copy of
  the code (Definition 3).
- **Data:** LEXA needed about 10^6 steps; our horizons are 7,000–30,000. Imagination is meant to buy data
  efficiency, but nothing shows it does at these lengths.
- **Temporal distances depend on the policy that collected the data** (survey, CE2/TLDR caveat).
