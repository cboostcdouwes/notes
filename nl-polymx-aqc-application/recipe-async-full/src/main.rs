mod descriptions;
mod dsl;
mod machine;
mod recipe;
mod sim;

use descriptions::{Descriptions, Language};
use dsl::{Ctx, Fault};
use sim::{Sim, SimConfig};

/// Runs RESETTING, STARTING and EXECUTING on a simulated cell.
#[cfg(test)]
async fn run_batch(config: SimConfig) -> (Result<(), Fault>, Sim) {
    let (sim, m) = start(config, Language::Nl);
    (run_sequences(&m).await, sim)
}

fn start(config: SimConfig, language: Language) -> (Sim, Ctx<Sim>) {
    let (sim, world) = Sim::start(config);
    (sim.clone(), Ctx::new(sim, world, Descriptions::recipe(), language))
}

async fn run_sequences(m: &Ctx<Sim>) -> Result<(), Fault> {
    recipe::resetting(m).await?;
    recipe::starting(m).await?;
    recipe::executing(m).await
}

#[tokio::main(flavor = "current_thread", start_paused = true)]
async fn main() {
    let language = match std::env::args().nth(1).as_deref() {
        None | Some("nl") => Language::Nl,
        Some("en") => Language::En,
        Some(other) => panic!("unknown language {other:?}; use nl or en"),
    };
    let (sim, m) = start(SimConfig { plates: 2, arm_home_after_reset: true, ..Default::default() }, language);
    let outcome = run_sequences(&m).await;
    println!("\n{outcome:?}, {} plates placed", sim.plates_placed());
}

#[cfg(test)]
mod tests {
    use super::*;
    use dsl::FaultKind;
    use machine::StationWait;
    use recipe::Reset;
    use sim::Failure;
    use std::collections::BTreeSet;

    fn plates(n: u32) -> SimConfig {
        SimConfig { plates: n, arm_home_after_reset: true, ..Default::default() }
    }

    fn count(trace: &[String], op: &str) -> usize {
        trace.iter().filter(|o| *o == op).count()
    }

    /// The commands between the first plate's `finish_place` and the next plate's pickup.
    fn second_plate_start(trace: &[String]) -> Vec<String> {
        let finished = trace.iter().position(|o| o == "logic.finish_place").unwrap();
        let picked = trace.iter().skip(finished).position(|o| o == PICKUP).unwrap() + finished;
        trace[finished + 1..picked].to_vec()
    }

    const PICKUP: &str = "robot_controller.prepared_stage:pickup_to_sled";

    #[tokio::test(start_paused = true)]
    async fn batch_places_every_plate_then_finalizes() {
        let (outcome, sim) = run_batch(plates(3)).await;
        assert_eq!(outcome, Ok(()));
        assert_eq!(sim.plates_placed(), 3);
        assert_eq!(sim.trace().last().map(String::as_str), Some("logic.finalize"));
    }

    #[tokio::test(start_paused = true)]
    async fn empty_input_finalizes_without_beginning_a_plate() {
        let (outcome, sim) = run_batch(plates(0)).await;
        assert_eq!(outcome, Ok(()));
        assert_eq!(count(&sim.trace(), "logic.begin_plate"), 0);
        assert_eq!(count(&sim.trace(), "logic.finalize"), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn next_plate_is_planned_from_the_look_ahead_photo() {
        let (outcome, sim) = run_batch(plates(2)).await;
        assert_eq!(outcome, Ok(()));
        assert_eq!(second_plate_start(&sim.trace()), ["logic.begin_plate"]);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_look_ahead_photo_photographs_the_next_plate_at_home() {
        let failure = Some(Failure::refuse("pallet_camera.observe", 2));
        let (outcome, sim) = run_batch(SimConfig { failure, ..plates(2) }).await;
        assert_eq!(outcome, Ok(()));
        let expected = ["logic.begin_plate", "pallet_camera.observe", "logic.begin_plate"];
        assert_eq!(second_plate_start(&sim.trace()), expected);
    }

    #[tokio::test(start_paused = true)]
    async fn unusable_observation_ends_the_cycle_before_any_robot_step() {
        let (outcome, sim) = run_batch(SimConfig { observation_error_code: 7, ..plates(1) }).await;
        let fault = outcome.unwrap_err();
        assert_eq!(fault.step, "check_photo_usable");
        assert!(matches!(fault.kind, FaultKind::CheckFailed(_)));
        assert!(!sim.trace().iter().any(|o| o.starts_with("robot_controller.prepared_stage")));
    }

    #[tokio::test(start_paused = true)]
    async fn failed_observe_at_home_faults_the_cycle() {
        let failure = Some(Failure::refuse("pallet_camera.observe", 1));
        let (outcome, _) = run_batch(SimConfig { failure, ..plates(1) }).await;
        let fault = outcome.unwrap_err();
        assert_eq!(fault.step, "photograph_pallet");
        assert!(matches!(fault.kind, FaultKind::CommandFailed { .. }));
    }

    #[tokio::test(start_paused = true)]
    async fn plan_ahead_that_times_out_faults_instead_of_photographing() {
        let failure = Some(Failure::stall("logic.begin_plate", 1));
        let (outcome, sim) = run_batch(SimConfig { failure, ..plates(1) }).await;
        assert_eq!(outcome, Err(Fault { step: "plan_pickup_from_previous_photo".into(), kind: FaultKind::StepTimeout }));
        assert_eq!(count(&sim.trace(), "pallet_camera.observe"), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_robot_stage_faults_the_cycle_at_that_stage() {
        let failure = Some(Failure::refuse("robot_controller.prepared_stage:sled_to_wait_a", 1));
        let (outcome, _) = run_batch(SimConfig { failure, ..plates(1) }).await;
        let fault = outcome.unwrap_err();
        assert_eq!(fault.step, "sled_to_wait_a");
        assert!(matches!(fault.kind, FaultKind::CommandFailed { .. }));
    }

    #[tokio::test(start_paused = true)]
    async fn scan_a_fault_is_returned_once_the_arm_stands_at_wait_a() {
        // The Sled starts on the rail-clear report, 15 s before the arm reaches WAIT_A.
        let failure = Some(Failure::refuse("slide_controller.move_to_scan_start", 1));
        let (outcome, sim) = run_batch(SimConfig { failure, ..plates(1) }).await;
        let fault = outcome.unwrap_err();
        assert_eq!(fault.step, "scan_a/move_sled_to_scan_start");
        assert!(matches!(fault.kind, FaultKind::CommandFailed { .. }));
        assert_eq!(sim.world().robot.unwrap().waiting_at, StationWait::WaitA);
    }

    #[tokio::test(start_paused = true)]
    async fn sled_passing_the_window_before_the_laser_starts_faults_the_scan() {
        let (outcome, _) = run_batch(SimConfig { sled_passes_window: true, ..plates(1) }).await;
        let fault = outcome.unwrap_err();
        assert_eq!(fault.step, "scan_a/check_scan_window_not_missed");
        assert!(matches!(fault.kind, FaultKind::CheckFailed(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn reset_withdraws_the_unpicked_plate_with_the_arm_confirmed_home() {
        let (sim, m) = start(plates(1), Language::Nl);
        assert_eq!(recipe::resetting(&m).await, Ok(Reset::UnpickedPlateReturnedToInput));
        assert_eq!(count(&sim.trace(), "logic.withdraw_unpicked"), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn reset_completes_without_withdrawing_when_the_arm_is_not_home() {
        let (sim, m) = start(SimConfig { arm_home_after_reset: false, ..plates(1) }, Language::Nl);
        let Ok(Reset::ArmNotConfirmedEmptyAtHome(declined)) = recipe::resetting(&m).await else {
            panic!("the withdrawal was not declined");
        };
        assert_eq!(declined.step, "confirm_arm_empty_at_home");
        assert_eq!(count(&sim.trace(), "logic.withdraw_unpicked"), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn silent_module_faults_the_reset() {
        let (outcome, _) = run_batch(SimConfig { robot_silent: true, ..plates(1) }).await;
        assert_eq!(outcome, Err(Fault { step: "await_modules_reset".into(), kind: FaultKind::StepTimeout }));
    }

    #[tokio::test(start_paused = true)]
    async fn refused_begin_batch_faults_starting() {
        let failure = Some(Failure::refuse("logic.begin_batch", 1));
        let (outcome, sim) = run_batch(SimConfig { failure, ..plates(1) }).await;
        assert_eq!(outcome.unwrap_err().step, "begin_batch");
        assert_eq!(count(&sim.trace(), "logic.begin_plate"), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn every_step_the_recipe_runs_has_a_description_and_no_description_is_unused() {
        // A full batch runs every step but the scan A fault hold, which a failed scan adds.
        let (_, full) = start(plates(2), Language::Nl);
        run_sequences(&full).await.unwrap();
        let failure = Some(Failure::refuse("slide_controller.move_to_scan_start", 1));
        let (_, failed) = start(SimConfig { failure, ..plates(1) }, Language::Nl);
        run_sequences(&failed).await.unwrap_err();

        let mut steps_run = full.steps_run();
        steps_run.extend(failed.steps_run());
        let described: BTreeSet<String> = Descriptions::recipe().steps().map(str::to_owned).collect();
        assert_eq!(steps_run, described);
    }

    #[test]
    fn description_without_a_text_for_every_language_is_rejected() {
        let yaml = "languages: [en, nl]\nsteps:\n  flip_lower:\n    en: Lowering the Flipper\n";
        assert!(Descriptions::parse(yaml).is_err());
    }

    #[test]
    fn description_is_given_in_the_chosen_language() {
        let yaml = "languages: [en, nl]\nsteps:\n  flip_lower:\n    en: Lowering\n    nl: Zakken\n";
        let descriptions = Descriptions::parse(yaml).unwrap();
        assert_eq!(descriptions.get("flip_lower", Language::Nl), Some("Zakken"));
        assert_eq!(descriptions.get("flip_lower", Language::En), Some("Lowering"));
    }

    #[tokio::test(start_paused = true)]
    async fn one_plate_sends_the_commands_in_recipe_order() {
        let (outcome, sim) = run_batch(plates(1)).await;
        assert_eq!(outcome, Ok(()));
        let expected = [
            "robot_controller.confirm_home",                       // RESETTING
            "logic.withdraw_unpicked",
            "logic.begin_batch",                                   // STARTING
            "logic.begin_plate",                                   // ahead: no photo yet, refused
            "pallet_camera.observe",
            "logic.begin_plate",
            "robot_controller.prepared_stage:pickup_to_sled",
            "logic.mark_picked",
            "logic.source_observable",
            "logic.refresh_scene",
            "robot_controller.prepared_stage:sled_to_wait_a",      // robot track
            "laser_detector.preconfigure",                         // sled track
            "slide_controller.move_to_scan_start",                 // on the rail-clear report
            "ai_detector.inspect",
            "slide_controller.return_to_load",
            "pallet_camera.observe",                               // robot track: look-ahead photo
            "laser_detector.start_scan",                           // laser track: window open
            "laser_detector.finish_scan",
            "flip_controller.lower",
            "flip_controller.vacuum_on",
            "slide_controller.release_begin",
            "flip_controller.lift",
            "slide_controller.release_end",
            "logic.refresh_scene",
            "robot_controller.prepared_stage:wait_a_to_flipper_pickup",
            "logic.refresh_scene",
            "robot_controller.prepared_stage:flipper_to_sled",
            "logic.refresh_scene",
            "robot_controller.prepared_stage:sled_to_wait_b",      // robot track
            "laser_detector.preconfigure",                         // sled track
            "slide_controller.move_to_scan_start",                 // on the WAIT_B permission
            "ai_detector.inspect",
            "slide_controller.return_to_load",
            "laser_detector.start_scan",                           // laser track
            "laser_detector.finish_scan",
            "logic.refresh_scene",
            "robot_controller.prepared_stage:wait_b_to_sled_pickup",
            "logic.refresh_scene",
            "robot_controller.prepared_stage:sled_to_output",
            "logic.refresh_scene_ahead",
            "robot_controller.prepared_stage:output_to_home",
            "logic.finish_place",
            "logic.finalize",
        ];
        assert_eq!(sim.trace(), expected);
    }
}
