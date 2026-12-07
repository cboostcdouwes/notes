//! recipe_stack_camera_inspection.yaml in full: RESETTING, STARTING and EXECUTING. Budgets are
//! the YAML's; step names describe what the step does. The operator's step descriptions are in
//! `config/step_descriptions.yaml`.

use std::future::Future;

use crate::dsl::{Ctx, Fault, FaultKind, secs};
use crate::machine::PackmlState::Resetting;
use crate::machine::*;

const SLED_BLOW_OFF: BlowOff = BlowOff { min_s: 1.0, lead_s: 0.0 };

#[derive(Debug, Clone, PartialEq)]
pub enum Reset {
    UnpickedPlateReturnedToInput,
    ArmNotConfirmedEmptyAtHome(Fault),
}

pub async fn resetting(m: &Ctx<impl Devices>) -> Result<Reset, Fault> {
    m.step("await_modules_reset", secs(405), m.wait_for(all_modules_reset)).await?;

    let return_unpicked_plate = async {
        m.step("confirm_arm_empty_at_home", secs(15), m.send(Robot::ConfirmEmptyAtHome)).await?;
        m.step("return_unpicked_plate_to_input", secs(5), m.send(Logic::ReturnUnpickedPlateToInput)).await?;
        m.step("await_input_stacks_remeasured", secs(5), m.wait_for(input_stacks_measured)).await
    };
    Ok(match return_unpicked_plate.await {
        Ok(()) => Reset::UnpickedPlateReturnedToInput,
        Err(fault) => Reset::ArmNotConfirmedEmptyAtHome(fault),
    })
}

pub async fn starting(m: &Ctx<impl Devices>) -> Result<(), Fault> {
    m.step("begin_batch", secs(5), m.send(Logic::BeginBatch)).await
}

pub async fn executing(m: &Ctx<impl Devices>) -> Result<(), Fault> {
    loop {
        m.step("await_input_stacks_measured", secs(5), m.wait_for(input_stacks_measured)).await?;
        if !m.check("check_plates_left", |w| Some(w.logic()?.plates_remaining > 0))? {
            break;
        }
        plate_cycle(m).await?;
    }
    m.step("close_batch", secs(5), m.send(Logic::CloseBatch)).await
}

async fn plate_cycle(m: &Ctx<impl Devices>) -> Result<(), Fault> {
    let plate = plan_pickup(m).await?;
    let pickup = Robot::stage(Stage::PickupToSled, &plate, &plate.pickup_scene);
    m.step("pickup_to_sled", secs(450), m.send(pickup)).await?;
    m.step("record_plate_picked", secs(5), m.send(Logic::RecordPicked(plate.uuid.clone()))).await?;
    m.step("remeasure_input_stack", secs(5), m.send(Logic::RemeasureInputStack(plate.uuid.clone()))).await?;
    m.step("await_input_stack_remeasured", secs(5), m.wait_for(|w| input_stack_remeasured_after(w, &plate))).await?;

    let scene = update_planning_scene_before(m, Stage::SledToWaitA).await?;
    let robot = async {
        run_stage(m, Stage::SledToWaitA, &plate, &scene).await?;
        m.step_allowed_to_fail("photograph_pallet_for_next_plate", secs(30), m.send(PhotographPallet)).await;
        Ok(())
    };
    scan_side_alongside_robot(m, Side::A, &plate, robot).await?;

    m.step("await_robot_at_wait_a_and_sled_home", secs(450), m.wait_for(robot_at_wait_a_and_sled_home)).await?;
    m.step("lower_flipper", secs(40), m.send_until(Flip::Lower, flipper_down)).await?;
    m.step("flipper_vacuum_on", secs(35), m.send_until(Flip::VacuumOn, |w| Some(w.flip()?.vacuum_on))).await?;
    let blow_off = Slide::BlowOffStart(SLED_BLOW_OFF);
    m.step("start_sled_blow_off", secs(50), m.send_until(blow_off, |w| Some(!w.slide()?.vacuum_on))).await?;
    m.step("lift_flipper", secs(40), m.send_until(Flip::Lift, flipper_up)).await?;
    m.step("stop_sled_blow_off", secs(50), m.send(Slide::BlowOffStop)).await?;
    update_planning_scene_and_run_stage(m, Stage::WaitAToFlipperPickup, &plate).await?;
    update_planning_scene_and_run_stage(m, Stage::FlipperToSled, &plate).await?;

    let scene = update_planning_scene_before(m, Stage::SledToWaitB).await?;
    scan_side_alongside_robot(m, Side::B, &plate, run_stage(m, Stage::SledToWaitB, &plate, &scene)).await?;

    update_planning_scene_and_run_stage(m, Stage::WaitBToSledPickup, &plate).await?;
    update_planning_scene_and_run_stage(m, Stage::SledToOutput, &plate).await?;
    let with_next_pickup = UpdatePlanningScene { with_next_pickup: true };
    let scene = m.step("update_planning_scene_with_next_pickup", secs(450), m.send(with_next_pickup)).await?;
    run_stage(m, Stage::OutputToHome, &plate, &scene).await?;
    let placed = Logic::RecordPlaced(plate.uuid.clone(), Outcome::Accepted);
    m.step("record_plate_placed", secs(450), m.send(placed)).await
}

async fn plan_pickup(m: &Ctx<impl Devices>) -> Result<Plate, Fault> {
    let from_previous_photo = PlanPickup { photo_id: None };
    match m.step("plan_pickup_from_previous_photo", secs(5), m.send(from_previous_photo)).await {
        Err(Fault { kind: FaultKind::CommandFailed { .. }, .. }) => {}
        planned => return planned,
    }
    let photo = m.step("photograph_pallet", secs(30), m.send(PhotographPallet)).await?;
    m.fault_unless("check_photo_usable", |_| Some(photo.error_code == 0), "the pallet photo is not usable")?;
    let from_new_photo = PlanPickup { photo_id: Some(photo.photo_id) };
    m.step("plan_pickup_from_new_photo", secs(5), m.send(from_new_photo)).await
}

async fn scan_side_alongside_robot(
    m: &Ctx<impl Devices>,
    side: Side,
    plate: &Plate,
    robot: impl Future<Output = Result<(), Fault>>,
) -> Result<(), Fault> {
    let scope = match side {
        Side::A => "scan_a",
        Side::B => "scan_b",
    };
    m.scope(scope, async |m| {
        let face = plate.face(side);
        let scan = async {
            tokio::try_join!(sled_scan_track(m, side, &face), laser_scan_track(m, &face))?;
            Ok(())
        };
        tokio::try_join!(robot, hold_fault_until_robot_at_wait_a(m, side, scan))?;
        m.step("finish_laser_scan", secs(600), m.send(FinishScan(face))).await?;
        Ok(())
    })
    .await
}

async fn sled_scan_track(m: &Ctx<impl Devices>, side: Side, face: &Face) -> Result<(), Fault> {
    m.step("prepare_laser", secs(300), m.send(Laser::Prepare(face.clone()))).await?;
    m.step("move_sled_to_scan_start", secs(450), async {
        m.wait_for(|w| robot_permits_sled_scan(w, side)).await?;
        m.send_until(Slide::MoveToScanStart(face.clone()), sled_at_scan_start).await
    })
    .await?;
    m.step("ai_inspection", secs(300), m.send(Inspect(face.clone()))).await?;
    let return_through_laser = Slide::ReturnToLoad(face.clone());
    m.step("return_sled_through_laser", secs(300), m.send_until(return_through_laser, sled_back_at_load)).await
}

async fn laser_scan_track(m: &Ctx<impl Devices>, face: &Face) -> Result<(), Fault> {
    m.step("await_sled_at_scan_start", secs(1800), m.wait_for(sled_at_scan_start)).await?;
    m.step("await_scan_window", secs(600), m.wait_for(scan_window_open_or_missed)).await?;
    m.fault_unless(
        "check_scan_window_not_missed",
        |w| Some(!w.slide()?.scan_window_passed),
        "the Sled passed the scan window before the laser started",
    )?;
    m.step("start_laser_scan", secs(300), m.send(Laser::StartScan(face.clone()))).await
}

async fn hold_fault_until_robot_at_wait_a(
    m: &Ctx<impl Devices>,
    side: Side,
    track: impl Future<Output = Result<(), Fault>>,
) -> Result<(), Fault> {
    let fault = match track.await {
        Ok(()) => return Ok(()),
        Err(fault) => fault,
    };
    if side == Side::A {
        let robot_at_wait_a = m.wait_for(|w| Some(w.robot()?.waiting_at == StationWait::WaitA));
        m.step_allowed_to_fail("hold_fault_until_robot_at_wait_a", secs(30), robot_at_wait_a).await;
    }
    Err(fault)
}

async fn update_planning_scene_before(m: &Ctx<impl Devices>, next: Stage) -> Result<Scene, Fault> {
    let name = format!("update_planning_scene_before_{}", next.name());
    m.step(&name, secs(450), m.send(UpdatePlanningScene { with_next_pickup: false })).await
}

async fn run_stage(m: &Ctx<impl Devices>, stage: Stage, plate: &Plate, scene: &Scene) -> Result<(), Fault> {
    m.step(stage.name(), secs(450), m.send(Robot::stage(stage, plate, scene))).await
}

async fn update_planning_scene_and_run_stage(m: &Ctx<impl Devices>, next: Stage, plate: &Plate) -> Result<(), Fault> {
    let scene = update_planning_scene_before(m, next).await?;
    run_stage(m, next, plate, &scene).await
}

// ---- conditions ----

fn all_modules_reset(w: &World) -> Option<bool> {
    Some(
        w.robot()?.state_complete == Some(Resetting)
            && w.slide()?.state_complete == Some(Resetting)
            && w.flip()?.state_complete == Some(Resetting),
    )
}

fn input_stacks_measured(w: &World) -> Option<bool> {
    Some(w.logic()?.input_stacks_measured)
}

fn input_stack_remeasured_after(w: &World, plate: &Plate) -> Option<bool> {
    let logic = w.logic()?;
    Some(logic.remeasured_after_plate == plate.uuid && logic.input_stacks_measured)
}

fn robot_permits_sled_scan(w: &World, side: Side) -> Option<bool> {
    let robot = w.robot()?;
    let robot_out_of_the_way = match side {
        Side::A => matches!(robot.waiting_at, StationWait::ClearOfSledRail | StationWait::WaitA),
        Side::B => robot.waiting_at == StationWait::WaitB,
    };
    Some(robot_out_of_the_way && robot.clear_of_sled_path)
}

fn sled_at_scan_start(w: &World) -> Option<bool> {
    Some(w.slide()?.cycle_stage == CycleStage::AtScanStart)
}

fn sled_back_at_load(w: &World) -> Option<bool> {
    let slide = w.slide()?;
    Some(slide.cycle_stage == CycleStage::Done && slide.at_load_position)
}

fn scan_window_open_or_missed(w: &World) -> Option<bool> {
    let slide = w.slide()?;
    Some(slide.scan_window_open || slide.scan_window_passed)
}

fn robot_at_wait_a_and_sled_home(w: &World) -> Option<bool> {
    let robot = w.robot()?;
    Some(robot.waiting_at == StationWait::WaitA && robot.clear_of_flipper_path && w.slide()?.at_load_position)
}

fn flipper_down(w: &World) -> Option<bool> {
    let flip = w.flip()?;
    Some(flip.at_down && !flip.at_up)
}

fn flipper_up(w: &World) -> Option<bool> {
    let flip = w.flip()?;
    Some(flip.at_up && !flip.at_down)
}
