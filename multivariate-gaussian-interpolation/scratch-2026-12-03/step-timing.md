# Step timing: infogain-steer's per-step work compiled into one function (2026-12-03)

Question: how fast is the leading agent's per-step work when it runs as one jitted function, against the hard
budget of about 1 ms of wall-clock per environment step (APPROACH.md, stage 2, *A budget per step*)? The Python loop
of `coverage_infogain.py` reports 3-19 ms per step, and random play alone about 2 ms there, so the harness hides the
method's own cost.

Script: `experiments/gcrl-maze/decoder/step_timing.py` (branch `work/step-timing`), tests `test_step_timing.py`.

## What one step does

layout-02, sprite screen through `curved-actions` (`environment.world("layout-02", 0.5, 0,
"embedded-sprite+curved-actions")`, 64 values, 16-D actions). One step: encode the screen with the inverse code
(width 16, latent 8); one gradient step of the code's multi-step inverse loss (with its InfoNCE forward head, as in
`coverage_learned.make_update`) on the code batch of pairs; every k steps, 2 Adam steps of the forward heads (MLP 2 x
64) on the head batch of transitions each, read through the current code; 32 random 16-D unit actions scored by the
heads (information gain and mean predicted next code); the action of most gain, or in every second 50-step stretch
the one whose predicted next code is nearest a target code; the world's move; the transition written into an
8,192-slot buffer that holds 6,000 steps of random play before each timed run. The landmark map is left out (timed
apart below).

- scanned: one jitted `lax.scan` over 1,000 steps, after compiling; mean (and best) of 3 runs, per step
- dispatched: the jitted single step called from Python each step (carry donated), waiting for its action;
  980 steps after 20 warm-up steps
- load: 1-minute load average before -> after the row, 12 cores, shared with another agent's CPU runs

## Results

GPU (cuda:0, free at the start: 0 % use; the other agent's CPU load was high, 8-16):

| setting | scanned ms/step | dispatched ms/step | load | scanned fits 1 ms | dispatched fits 1 ms |
|---|---|---|---|---|---|
| world step + buffer write only (random action) | 0.113 | 1.07 | 8.2 -> 9.9 | yes | no |
| heads 5, every 1, batch 64, code batch 32 (base) | 0.494 | 1.60 | 9.9 -> 13.5 | yes | no |
| heads 5, every 4 | 0.362 | 1.86 | 13.5 -> 15.6 | yes | no |
| heads 5, every 16 | 0.323 | 1.97 | 15.6 -> 13.1 | yes | no |
| heads 3, every 1 | 0.451 | 1.69 | 13.1 -> 12.4 | yes | no |
| heads 3, every 4 | 0.354 | 1.64 | 12.4 -> 13.4 | yes | no |
| heads 5, every 1, batch 32, code batch 16 | 0.455 | 1.42 | 13.4 -> 12.8 | yes | no |
| heads 5, every 4, batch 32, code batch 16 | 0.355 | 1.48 | 12.8 -> 11.7 | yes | no |
| heads 5, every 1, batch 128, code batch 64 | 0.518 | 1.25 | 11.7 -> 11.6 | yes | no |
| heads 3, every 16, batch 32, code batch 16 | 0.294 | 1.33 | 11.6 -> 10.0 | yes | no |

CPU (XLA's own threads, GPU hidden):

| setting | scanned ms/step (best) | dispatched ms/step | load | scanned fits 1 ms | dispatched fits 1 ms |
|---|---|---|---|---|---|
| world step + buffer write only (random action) | 0.006 | 0.38 | 7.8 -> 7.5 | yes | yes |
| heads 5, every 1, batch 64, code batch 32 (base) | 1.61 (1.50) | 2.05 | 7.5 -> 7.2 | no | no |
| heads 5, every 4 | 0.76 (0.66) | 1.12 | 7.2 -> 6.6 | yes | no |
| heads 5, every 16 | 0.52 (0.45) | 0.93 | 6.6 -> 6.7 | yes | yes |
| heads 3, every 1 | 1.38 (1.18) | 1.82 | 6.7 -> 6.4 | no | no |
| heads 3, every 4 | 0.58 (0.55) | 0.86 | 6.4 -> 6.9 | yes | yes |
| heads 5, every 1, batch 32, code batch 16 | 1.39 (1.20) | 1.99 | 6.9 -> 6.3 | no | no |
| heads 5, every 4, batch 32, code batch 16 | 0.55 (0.54) | 1.01 | 6.3 -> 5.8 | yes | borderline |
| heads 5, every 1, batch 128, code batch 64 | 2.51 (2.37) | 2.84 | 5.8 -> 5.7 | no | no |
| heads 3, every 16, batch 32, code batch 16 | 0.39 (0.33) | 0.60 | 5.7 -> 6.2 | yes | yes |

Compile: 4-8 s per setting, once.

## Landmark map (Python, timed apart)

On the codes of a 7,000-step play of the base setting (GPU run; numpy on the CPU, load 10.0 -> 9.2):
479 landmarks; `coverage_learned.Map.rebuild` 512 ms per rebuild, which at one rebuild per 250 steps is 2.0 ms per
step on average (and a 0.5 s stall at each rebuild); `Map.nearest` between rebuilds 0.057 ms per step. The rebuild
grows with the play (all codes against all landmarks), so it alone breaks the budget at this play length.

## Findings

- Compiled, the method's per-step work fits 1 ms on the GPU in every setting tried (0.29-0.52 ms; the base setting
  0.49 ms). On the GPU the batch sizes and number of heads barely matter: the time is the chain of small dependent
  kernels, not arithmetic.
- On the CPU the base setting is over (1.6 ms); training the heads every step is most of it (every 4: 0.76 ms, every
  16: 0.52 ms). Halving the batches or using 3 heads at every step does not bring it under 1 ms (1.4 ms); larger
  batches (128/64) cost 2.5 ms.
- Calling the step from Python once per step costs a fixed overhead: about 0.4 ms on the CPU and about 1 ms on the
  GPU under this load (world-only rows), so on the GPU no setting fits 1 ms dispatched; on the CPU heads every 16,
  heads 3 every 4, and heads 3 every 16 with half batches fit. The Python loop's 3-19 ms is then likely mostly the
  harness (its Python memory and goal choice between stretches, and the landmark map's rebuilds), not the method's
  compiled work; not measured here.
- So the method fits the budget when it runs in a compiled loop (the world inside the scan, as with these JAX worlds)
  with the heads trained every 4 or more steps on the CPU, or every step on the GPU; the landmark map's rebuild must
  become incremental or move into the compiled step to fit.
- Caveats: the machine was shared (load 6-16 on 12 cores), so the CPU numbers are upper bounds; the fast test suite
  took 11-13 s under this load (`./tests.sh --all`; the new tests are marked slow, 31 s together, mostly compiling).
