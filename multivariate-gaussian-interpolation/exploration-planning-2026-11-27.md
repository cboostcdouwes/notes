# Planning exploration: what the sources support for the graph learner (2026-11-27)

Asked by the user after `frontier-01` (seed 1 held in one corridor). One research agent, sources as it reported
them; my own offline check (`TODO.md`, second session) changes its diagnosis.

## The check against the diagnosis
The agent's reading (the step model generalises "wall" over untried exits: pessimism) is only half right. Seed 1's
model sends 40 to 47 % of the true exits into unseen cells, and newness rates exit places clearly higher. What
holds the agent: exits are 0.33 % of moves from about 2 % of kept states, 16 kept states drawn uniformly rarely
include one, and the 64-sample newness picks the exit over the start's other moves in only 16 to 37 % of cases.
So the candidate set and the score's noise come first; the model's half-pessimism second.

## Sources (as the agent reported reading them)
- MBIE-EB, Strehl & Littman 2008 (full text read, §3.2): Q = R + γ ΣT max Q + β/√n(s,a); untried pairs valued at the
  maximum; PAC-MDP. https://www.ics.uci.edu/~dechter/courses/ics-295/winter-2018/papers/2008-littman-aij-main.pdf
- González-Baños & Latombe 2002 (full text, eq. 1): next view maximises A(q)·exp(−λL(q)), gain against path length.
  https://ai.stanford.edu/~latombe/cs326/2002/nbv.pdf
- IM-DSG, Bagaria et al., RLJ 2025 (method read, results not): graph planning with optimistic untried edges
  (c/√(N+1)), node to expand drawn by exploration value. https://cs.brown.edu/people/gdk/pubs/intrinsic_dsg.pdf
- Abstract or snippet only: H-UCRL (https://arxiv.org/abs/2006.08684), Osband randomized value functions and
  random priors (https://arxiv.org/abs/1703.07608, https://arxiv.org/abs/1806.03335), Hazan max-entropy
  (https://arxiv.org/abs/1812.02690). Ramakrishnan et al. IJCV 2021, results read via ar5iv: frontier exploration
  best on noise-free occupancy, worst under noise. https://ar5iv.labs.arxiv.org/html/2001.02192
- Agent's own derivation, no source: with no reward and a bonus on unknown pairs only, the optimistic optimum is
  "go to the nearest unknown pair", greedy mapping; the grid explorer (420 to 616 steps) is R-max on known structure.

## Candidates
- A. R-max / MBIE-EB on the landmark graph: tried directions counted per landmark (sectors), a bonus on untried
  ones, the goal the landmark with least graph time minus bonus, then the untried direction taken there; a blocked
  try counts as known. Fixes both measured causes (all landmarks are candidates; counts instead of the noisy
  newness) and the travel cost; needs no step model in the choice. Open: sectors, threshold m, the noise
  coordinate (counts per landmark by learned time).
- B. Travel discount on the present score (exp(−λd) or 1/(1+d)); `--per-travel` did not help novel goals
  (finding 36).
- C. An ensemble of step models, best case or disagreement over members; for the half of exits the model shortens,
  and for the noise maze.
- Not recommended: max-entropy / Skew-Fit (LGE found it no better than random), BAMDP solvers (intractable).

## The ensemble check (2026-11-27, scratch `ensemble.py`)
Five step models of the learner's form, trained offline on seed 1's 12,000 steps of `frontier-01` (5,500 steps of
batch 256), measured at 3,000 kept states x 32 directions (313 exits, 5,166 blocked, 90,521 free moves). Spread =
the members' predicted places' standard deviation, in position units (a full step is 0.5).

| | exits | blocked | free | exits among the 0.5 % most disputed | exit most disputed at its start |
|---|---|---|---|---|---|
| (a) different inits | 0.060 | 0.034 | 0.025 | 15 % (base 0.33 %) | 30 % of 61 |
| (b) bootstrap + random prior | 0.062 | 0.038 | 0.027 | 11 % | 31 % of 61 |

Disagreement marks exits (2.4 times free moves, 45 times enriched at the top) but per start picks the exit about as
seldom as newness did (16 to 37 %). The members share the wrong generalisation on about half the exits (each sends
46 to 47 % into unseen cells, their mean 48 to 49 %). Bootstrap and random priors change nothing here. The maze is
deterministic, so the spread is all epistemic; the aleatoric split is untested.

## Against the person (layout-01, scratch `compare_exploration.py`, 2026-11-27 evening)
The person's stream: 5 blocks of 50 free steps, each followed by 5 evaluation runs from drawn starts to given goals
(hidden walls: 1,250 steps; walls shown: 1,000, no free steps). 55 to 71 % of the person's steps are standing still.

| | C end | C >= 0.5 at | new cells per step, first 250 | cos of successive moves | reversals |
|---|---|---|---|---|---|
| person, hidden walls | 0.68 (1,250 steps) | 540 | 0.22 (free steps 0.31) | 0.78 | 0.05 |
| person, walls shown | 0.61 (1,000) | 645 | 0.23 | 0.85 | 0.04 |
| graph-no-policy-01 | 1.00 | 1,447 to 1,500 | 0.10 to 0.15 | 0.12 | 0.31 |
| frontier-01 seed 0 / 1 | 0.98 / 0.27 | 301 / never | 0.45 / 0.14 | 0.65 | 0.09 to 0.12 |
| untried-02 seed 0 / 1 | 1.00 / 0.58 | 430 / 9,282 | 0.36 / 0.11 | -0.03 / -0.29 | 0.42 / 0.56 |

The person reaches the level having seen 61 to 68 % and never sees 95 %; the agents reach it only near 95 %
(about 4,300 steps). The early rate of the better agent seeds matches the person's; the gap is the tail (80 to 95 %
takes the agents 1,500 to 2,700 steps) and the zig-zag. The person's evaluation runs start at drawn places, jumps
the agent's single stream never gets.
