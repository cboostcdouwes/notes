# Items for the end-of-session report (lead, collected during the night)

## For the owner to decide
- Stage-1 rows the cars fail: must pass or only reported.
- Defaults left off, with evidence: area_graph (+ area_landmarks; Dubins regresses), ground_tries (closing form; findings 200-203, 208 support on), settle (acting-only, delay/momentum gains; finding 204, second seed queued), landing_action (finding 207, partial), crowded_tries (mixed, finding 107).
- NEW DEFAULTS merged 02:00 (a08208b): step model with a measured-scale Fourier layer beside the raw observation, gain learned from 0 (model_fourier 64, model_fourier_measured), and failed_goals. Wins or ties on layout-01/02/03, door, noise, no-hints, random step, headwind; Dubins areas at the rule edge (+0.0055 two-seed mean; seed 1 even). Layout-01 plain J worse early (leaves the goal while the model is young; J^record fine). Changes the quasimetric-model canary: canaries.json to be rewritten on the owner's word (near_goal, search_lengths, graph_untrusted also changed it).
- Momentum's score uses the position cost and ignores velocity; problem statement wants a cost greedy-optimal; a value-iteration truth exists (partner 2, notes p2/momentum_truth.py). K17 fails under both.
- Headwind seeing line (ground explorer 522/552 after the seeing fix, finding 210); the agent with ground tries now 993, 1.9x: inside the gate.
- Seeing fix (finding 210) changes every seeing number; old runs re-read by gcrl results, stored run-time C curves not.
- Fast tests are 60-90 s under GPU load (target 10 s).

## Tools built tonight
- `gcrl continue ID --steps N` (continue a stored run; store grown; parent's curve carried).
- Queue: retries entries that ran out of GPU memory (2x, 2 min wait).
- Live page: queue section, run notes; sweeps with members evaluated at different steps.

## Main lessons of the night (for the report's head)
- Layout-03's short far time is the step model's leak through walls (finding 214: a leak-free step in the targets: far ratio 0.37 -> 1.07). Not capacity (82), not the min bias (213), not the under-2 targets (214).
- The one-way door is learnable once the step model doesn't leak (302-304); continuity of d was not the limit.
- Layout-03 oracle (partner 1, L4): true legs + 16 wall-crossing edges cut -> 0.006; edge cleanup built (L5, precision 0.98, recall 0.93 offline).
- Momentum: min bias real there (212), three remedies take K17 from 3.3x to 2.3x plain (215).
- Seeing score bug fixed (210): headwind seeing now 1.9x the explorer, inside the gate.
- 02:20 caution (partner 3): door at 12,000 with the new default set 0.030 (3 of 4 door runs fail) vs plain-model base 0.010; the set's model is the sharpest, but its learned time across the door is short (9.2 vs truth 16); suspect failed_goals (less door experience: 264 vs 1,330 steps on the line). Split runs 187-188 decide; if failed_goals is the cost, the default set fails the door row and failed_goals should go back to off. Also revises 302: on current code the plain model learns the door by 12,000 too.
- 02:45 correction: failed_goals back OFF by default (door split: measured model without it 0.005, plain with it 0.019, both 0.030). Present default = measured-Fourier step model only. Narrow form --failed-goal-sectors least opt-in, being tested on door + layout-03 s1. Finding 307 revises 302 (the leak was not the door's limit on present code).
- Time-to-goal learning rate x4 (partner 2, finding 220): layout-03 0.147 -> 0.086 at 12,000, same ops; beats continuing to 24,000 (0.103). Seed 1 + layouts 01/02 + door no-harm checks running; if they pass, a time_learning_rate default.
- Edge cleanup (partner 1): rule matches the true wormhole list on mset-03 (101 edges); harness: true legs + cut -> 0.009. Training probe running.
- 03:00 NEW DEFAULT merged: time_learning_rate 2e-3 (time-to-goal's rate x4; finding 220). Layout-03 s0 0.147 -> 0.086, s1 0.130 -> 0.112; door 0.004; layout-01 equal (J better); layout-02 0.011 vs 0.007 (one seed, small cost, level later 2,692 vs 1,811). Same ops. Canaries stale (owner's word).
- --graph-cells (T4) merged opt-in: layout-03 0.224 -> 0.028 by rescore, but layout-01 0.008 -> 0.019 and 1.12e9 ops (over budget).
- Present agent now: tonight's earlier defaults + measured-Fourier step model + time_learning_rate 2e-3. failed_goals off; narrow form (--failed-goal-sectors least) candidate.
- Rate x4 costs layout-02 a little on both seeds (finding 225: J^record +0.002/+0.004, level later); gains far more on layout-03 and the door. Kept as default; owner to see the trade.
- K18 on current defaults (finding 224): delay 2.2-2.5x plain (settle 0.053 vs 0.059). K17 4.4x (223), failing; momentum seed spread up to 0.1.
- Finding 227 (4 seeds batched, main): K17 momentum+areas 0.093 vs plain+areas 0.014 -> 6.6x, failing; seed spread +-0.015. Settle: J 0.148 -> 0.105 in every seed, J^record nil.
- Method lesson: single runs across code changes misled twice tonight; noisy beds need batched seeds (--seeds 0 1 2 3, one run) and a same-code base. Put into the probe recipe (C13) next session.
- Owner trade-off (findings 229/230): step model's learning rate 2e-3 helps layout-03 (0.141/0.136 vs 0.166/0.224, seeds 0/1) but costs Dubins areas (4 seeds: 0.145 vs 0.111; area time alone at 2e-3: 0.131). Not changed; only the time-to-goal is at 2e-3 (moving into the method so baselines keep 5e-4).
- Layout-03 seed 1 seeing: the goal-behind-a-wall trap (finding 304 again) on current code, stall at 0.71 to ~7,000 steps in batched runs; single-seed run saw 95 % at 1,912 -> chaotic; failed-goal patience (N=4) being probed.
- KEY (findings 231, 310): layout-03 is chaotic per seed: any rounding change (batching, a merge) re-draws the run. J^record sd ~0.05 per run; 3 seeds resolve the mean to +-0.03 and differences only of ~0.08+. Most single-run layout-03 gains tonight (0.02-0.06) are within noise; the large ones (0.23 -> 0.09-0.11) are not. Seeing is bimodal (median 1,626; 28 % of runs after 3,000, up to 11,974): the gate's median over seeds handles it, single comparisons don't. Comparisons need seeds on both sides.
- Merged opt-in: edge cleanup v3 (layout-03 0.107 vs 0.125, no cost on 01/02), --failed-goal-patience, --model-hidden. Candidate: 128x128 step model + gradient every 4 (8.9e8 ops; layout-03 batched 0.098/0.156 vs 0.166/0.224); checks 281-292 running.
- Owner trade-off (finding 233, 3 seeds): ground tries pass K7 headwind (finding 232) but slow layout-03's median seeing 1,288 -> 1,843 (just over 3x the grid explorer); layout-01/02 equal; J^record within noise. Left opt-in.
- Findings 311-312: on four layout-03 seeds neither the 128x128 step model + gradient every 4 nor failed-goal patience helps; the trap hits ~1 run in 6 on current code.
- HEADLINE CANDIDATE (04:30): --graph-cells 0.5 in TRAINING on layout-03, 4 seeds batched (20261129-040126-cells-03-s0123): J^record 0.019/0.016/0.016/0.023 vs base 0.125/0.109/0.108/0.143; person's level by 12,000 on 3 of 4; no trapped runs; seeing 1,118-2,871. Cost 1.19e9 ops/step (19 % over budget). In-budget form (partner 4) and cost reading on 01/02/door/Dubins (partner 3) running.
- HEADLINE CANDIDATE 2 (04:45, in budget): edge cleanup counted at graph build + joined legs (partner 1, v4, joined-cleanup4-03): layout-03 3 seeds 0.020/0.020/0.038 (mean 0.026) vs base 0.125/0.224/0.108 (0.152); layout-01 0.005 vs 0.005; layout-02 0.011 vs 0.013. Pending: same-code base, door/noise/headwind, ops count. Both need moved coordinates (off otherwise).
- Momentum and delay: far time right on current defaults (T15; finding pending from partner 2); near band too long (1.2-1.9); the gap is in acting / near band.
- Gate preview on layouts 01-03 (partner 2, cards.md): seeing median ratio 2.85 (passes narrowly) for main and for main + joined legs/cleanup. Reaching: main never (mean 0.064 at 8,300; layout-03 0.17); with joined legs + cleanup at 6,902 (0.018) but resting on few seeds at the level; more seeds queued (layout-03 seeds 3-5, layouts 01/02 seeds 1-2, 12,000).
- In-budget cells merged opt-in (finding 509, 8.39e8 ops); the cells' gain is acting only (313); acting-rule card running.
- INCIDENT 04:31-09:12: machine out of memory (31 GB): three CPU `gcrl rescore` processes (4-5 GB each; at least the killed one uncapped, others capped at 6G each but side by side) + three training runs + a capped 5 GB script + pytest. Kernel killed one gcrl; systemd stopped VS Code's whole scope (25 GB peak) with all Claude sessions, queue server, live page and runs. ~4.5 h lost. Fix: queue server and live page now run as their own systemd units (gcrl-queue MemoryMax 16G, gcrl-live 4G); every non-queue JAX process (gcrl rescore included) in the shared slice gcrl-offline.slice (10G together, 6G each); memory watch on. Entries 328/331/332 requeued as 341-343.
