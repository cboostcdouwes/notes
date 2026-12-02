# Follow-up predictions (written 2026-12-02 01:45, before the runs)

tree-10 sprite, seeds 0-3 paired, full horizon 21,492; seeds 0-1 of the defaults (0.511, 0.306) and of WIDTH 16
BATCH 32 TRAIN_PER_STEP 1 (0.442, 0.362) reused from the earlier logs (main's merge leaves the defaults' behaviour
unchanged: `Planner.arrived` is `cell == expected` unless FOLLOW is set).

(a) TRAIN_PER_STEP 1 against 2 at the defaults: within +-0.05, mean difference about +0.02; not the layout-02 lead
    (+0.05), since on tree-10 the code matters and one step a step learns it more slowly.
(b) WIDTH 16, BATCH 32, TRAIN_PER_STEP 1 against the defaults: within +-0.05 (seeds 0-1 already -0.07, +0.06).
(c) with TRIES near and METRIC inverse: both settings higher than without, by about 0.05; the gap between them
    stays within +-0.05. Count: near adds a history comparison per step (L (3 LATENT + 1)) and at each rebuild
    (n L (3 LATENT + 1) + 2 n L bins), so the 100-step window at WIDTH 16 rises from about 6e6 to about 1e7.
