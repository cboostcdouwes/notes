# Async recipe, full

`recipe_stack_camera_inspection.yaml` (application repo, camera-guided pickup with laser and AI
inspection on both sides) rewritten in full as Rust + tokio: RESETTING, STARTING and EXECUTING,
every step. It is the second recipe after `../recipe-async-poc`, which did `recipe_dip.yaml` and
explains the syntax trade-offs; those still hold and are not repeated here.

Source: `nl-polymx-aqc-application` at `81205b7` (branch `feat/flexcompose-integration`), made
2026-12-04. Requires Rust 1.88 or newer (edition 2024, let chains).

```sh
cargo run    # reset, start and a 2-plate batch on simulated time, prints a step log in Dutch
cargo run -- en   # the same in English
cargo test   # batch, look-ahead photo, faults per path, reset withdrawal, golden command trace
```

`src/recipe.rs` is about 250 lines, comments included; the YAML has 769 lines and 76 steps.

## What the full recipe adds over the PoC

| YAML | Rust |
|---|---|
| `actions` | `m.send(cmd)`: waits only for the module's reply |
| `actions` + `wait_for` | `m.send_until(cmd, condition)` |
| `result_map` + `{{ logic.cycle_* }}` templates | the command returns a value: `let plate = m.send(PlanPickup { .. })`, then `plate.uuid` |
| `on_failure: goto X` | `match` on the step's result (`plan_pickup`), or `?` |
| `branch_on` / `if_true` / `if_false` | `m.check(..)` in an `if`; `m.fault_unless(..)` when the false branch faults |
| `goto await_source` loop | `loop` |
| `post_actions` + `wait_for_post` | the next lines of the same step body |
| three-track `parallel` | `tokio::try_join!` over three futures |
| `scan_a_*` / `scan_b_*` copies | `scan_side_alongside_robot(m, Side::A, ..)` / `Side::B`, steps named `scan_a/…`, `scan_b/…` |
| `*_fault` steps sending `logic.fault` | gone: a returned `Err` faults the sequence |
| `description` | `config/step_descriptions.yaml`, per language |

## Findings

- **`logic.fault` exists only to fault the engine.** `machine_node.py` refuses the op before
  doing anything, and the refusal is what faults the sequence. So the engine always reports
  `command_failure` at a `*_fault` step with "stack cycle refused"; the real cause is only in
  the `on_failure` log line. The code returns the real cause, e.g.
  `Fault { step: "scan_a/to_scan_start", kind: CommandFailed { .. } }`.
- **Plate values are locals, not signals.** The interface map explains that `begin_plate`'s
  results are frozen into dedicated `cycle_*` signals so status samples cannot overwrite them.
  A local variable cannot be overwritten, so that concern goes away.
- **The inspection variant is generated because YAML has no functions.**
  `scripts/make_recipe_inspection.py` writes this recipe from `recipe_stack_camera.yaml`. The
  same is true of `make_recipe_a_up.py` and `make_recipe_early_start.py`. In code each would be
  a parameter or a function, not a generated file. Those two variants are not implemented here.
- **The scan-A fault hold loses the cause in YAML.** When `executing_scan_a_fault` times out
  waiting for WAIT_A, the engine reports the hold's timeout. The code returns the scan's fault
  and logs the hold's timeout.
- **The look-ahead photo could be passed as a value.** The YAML cannot carry the photo across
  loop iterations, so `begin_plate` takes "the freshest" without naming it. In code the
  observation could be handed to the next cycle. This rewrite keeps the YAML's behaviour
  because the logic also applies a freshness rule.

## Where this differs from the YAML

- Step, command and signal names describe what they do, not the YAML's or the interface
  map's (`source_observable` → `remeasure_input_stack`). Scan steps sit inside a `scan_a` /
  `scan_b` scope. `Command::op()` gives each command's interface-map name, which the
  command trace uses.
- Two failures are deliberately ignored: a failed photo for the next plate, and a hold that
  times out. Both use `m.step_allowed_to_fail`; the step log still shows them.
- `logic.fault` is never sent (see Findings).

## Step descriptions

`config/step_descriptions.yaml` holds the operator HMI's text for each step, in the error
catalogs' format (`en:`, `nl:` under each key). Keys are step names as the step log prints
them, scopes included. A test checks that the steps the recipe runs and the described steps
are the same set, so renaming or adding a step without its description fails. The Dutch texts
need a native speaker's review, and the terms (slede, flipper) should match the floor's.

Files: `recipe.rs` (the recipe), `dsl.rs` (primitives), `machine.rs` (commands, replies,
signals), `descriptions.rs` (step descriptions), `sim.rs` (simulated cell with command trace),
`main.rs` (run + tests).
