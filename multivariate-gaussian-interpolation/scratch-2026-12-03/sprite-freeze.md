# Sprite freeze: one action for the whole run on embedded-sprite (2026-12-03)

Worktree `.worktrees/sprite-freeze`, branch `work/sprite-freeze`; failing test committed a15cf26 (not merged).

## Symptom, corrected
- Both runs repeat one action from **step 0**, not from learn-start: every stored chunk of
  `20261203-013925-0a-sprite-own-actions-02` (2-D actions) and `20261203-013100-0a-embedded-sprite-02` (16-D)
  holds 1 distinct action, the first chunk (steps 0-249) included. The agent's position never changes
  (position spread 0 over steps 500-999): it pushes into one wall for the whole run.

## Evidence
- Stored observations (64 sprite pixels): nearest other kept observation 1.00 min / 1.17 median apart;
  the place radius `EARLY_REACH * step_scale` = 0.25. With `moves_observation=False`, `moved_coordinates` is
  None and `local_tries` measures distance over all 64 pixels, noise included. Result: tries all zero at
  every step (checked at t = 10, 200, 499), while the true position shows 10, 200, 499 tries in the held sector.
- Instrumented 600-step CPU run (jax.debug.print in collect, since removed): step 0 arrived=False; steps 1-599
  arrived=True, min(here)=0, early action == held action; graph built from step 255, still arrived=True.
- `early_try` with all-zero tries keeps the held action for every key (held sector gets -0.5 tie-break).

## Root cause
- `collection.py:239-245` `local_tries`: raw-observation distance over all coordinates when actions do not move the
  observation; under per-step noise no two kept steps are ever "at the same place", so the place shows zero tries.
- `collection.py:261-272` `early_try` (tie-break line 269): the held direction is kept while its sector is among the least tried; with
  every sector at zero it is kept forever.
- `collection.py:544` excursion `open_here = jnp.min(here) == 0`: always true, so the excursion started at the
  first arrival never ends; after the graph is built `greedy = early` (line 484) keeps overriding the search.
- picture-agent works because without noise an observation of one place repeats exactly (distance 0).
- Not the cause: NaN/inf argmax, random hold (`random_hold` 0), the searcher (never consulted after step 1).

## Options (design question, not fixed)
1. Count places by learned time from the start, not raw pixels: `places learned` exists but only after the first
   build; before it there is no learned metric, so the early phase still freezes.
2. Count the agent's own consecutive steps as being at the place it acted from (a try of the held sector at the
   place the step began), so the held direction yields after it was tried regardless of observation distance.
3. A place radius measured from the kept observations themselves (like `local_scale`'s step), which would grow
   with the noise floor: under noise wider than a step it merges distinct places.
4. Cap how long early_try holds a direction (a step count): simple, but a workaround of the place problem.

## Side notes
- `uv run gcrl train` in a worktree auto-commits "the code of run" commits; the probe print landed in
  a8a71c5, af25d01, 02e6a61 and was removed by 2c86774.
- `./tests.sh --all` took 10.0 s pytest / 13.1 s total with a warm cache (cold: 74 s): at the limit.
