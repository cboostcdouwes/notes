//! The commands, their replies and the signals the recipe reads, as types.
//!
//! A command whose interface-map entry has a `result_map` returns its result as a value
//! (`PlanPickup` returns a `Plate`), so the recipe passes plate values on as arguments instead
//! of `{{ logic.cycle_* }}` templates.

use std::future::Future;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackmlState {
    Resetting,
}

/// The latest status message of each module; `None` until its first message arrives.
/// The detectors and the pallet camera publish no status the recipe reads.
#[derive(Debug, Clone, Default)]
pub struct World {
    pub robot: Option<RobotStatus>,
    pub slide: Option<SlideStatus>,
    pub flip: Option<FlipStatus>,
    pub logic: Option<LogicStatus>,
}

impl World {
    pub fn robot(&self) -> Option<&RobotStatus> {
        self.robot.as_ref()
    }
    pub fn slide(&self) -> Option<&SlideStatus> {
        self.slide.as_ref()
    }
    pub fn flip(&self) -> Option<&FlipStatus> {
        self.flip.as_ref()
    }
    pub fn logic(&self) -> Option<&LogicStatus> {
        self.logic.as_ref()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StationWait {
    #[default]
    None,
    ClearOfSledRail,
    WaitA,
    WaitB,
}

#[derive(Debug, Clone, Default)]
pub struct RobotStatus {
    pub state_complete: Option<PackmlState>,
    pub waiting_at: StationWait,
    pub clear_of_sled_path: bool,
    pub clear_of_flipper_path: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CycleStage {
    #[default]
    Idle,
    Moving,
    AtScanStart,
    Returning,
    Done,
}

#[derive(Debug, Clone, Default)]
pub struct SlideStatus {
    pub state_complete: Option<PackmlState>,
    pub vacuum_on: bool,
    pub at_load_position: bool,
    pub cycle_stage: CycleStage,
    pub scan_window_open: bool,
    pub scan_window_passed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FlipStatus {
    pub state_complete: Option<PackmlState>,
    /// End-of-stroke switches, not the commanded position.
    pub at_up: bool,
    pub at_down: bool,
    pub vacuum_on: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LogicStatus {
    pub input_stacks_measured: bool,
    pub plates_remaining: u32,
    pub remeasured_after_plate: String,
}

// ---- replies ----

#[derive(Debug, Clone, PartialEq)]
pub struct Scene(pub String);

/// `PlanPickup`'s result: the values the YAML freezes into `logic.cycle_*` signals.
#[derive(Debug, Clone, PartialEq)]
pub struct Plate {
    pub uuid: String,
    pub source_slot: u32,
    pub dest_slot: u32,
    pub thickness_mm: f64,
    pub pickup_scene: Scene,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

/// One face of a plate, as the detectors and the Sled's scan commands name it.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub plate_uuid: String,
    /// Input stacks are loaded A side up, so scan A inspects the topside.
    pub topside: bool,
    /// Only the laser's commands map it; the Sled's and the AI's ignore it.
    pub thickness_mm: f64,
}

impl Plate {
    pub fn face(&self, side: Side) -> Face {
        Face { plate_uuid: self.uuid.clone(), topside: side == Side::A, thickness_mm: self.thickness_mm }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PalletPhoto {
    pub photo_id: String,
    pub error_code: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Receipt(pub String);

/// What a module's command returns; most return `Done`.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Done,
    Plate(Plate),
    Scene(Scene),
    PalletPhoto(PalletPhoto),
    Receipt(Receipt),
}

// ---- commands ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    PickupToSled,
    SledToWaitA,
    WaitAToFlipperPickup,
    FlipperToSled,
    SledToWaitB,
    WaitBToSledPickup,
    SledToOutput,
    OutputToHome,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::PickupToSled => "pickup_to_sled",
            Stage::SledToWaitA => "sled_to_wait_a",
            Stage::WaitAToFlipperPickup => "wait_a_to_flipper_pickup",
            Stage::FlipperToSled => "flipper_to_sled",
            Stage::SledToWaitB => "sled_to_wait_b",
            Stage::WaitBToSledPickup => "wait_b_to_sled_pickup",
            Stage::SledToOutput => "sled_to_output",
            Stage::OutputToHome => "output_to_home",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Robot {
    /// No motion: succeeds only while the empty arm is parked at HOME.
    ConfirmEmptyAtHome,
    /// `planner_route` is always `sled`, so it is left to the interface mapping.
    PreparedStage { stage: Stage, source_slot: u32, dest_slot: u32, thickness_mm: f64, scene: Scene },
}

impl Robot {
    pub fn stage(stage: Stage, plate: &Plate, scene: &Scene) -> Self {
        Robot::PreparedStage {
            stage,
            source_slot: plate.source_slot,
            dest_slot: plate.dest_slot,
            thickness_mm: plate.thickness_mm,
            scene: scene.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlowOff {
    pub min_s: f64,
    pub lead_s: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Slide {
    MoveToScanStart(Face),
    ReturnToLoad(Face),
    BlowOffStart(BlowOff),
    BlowOffStop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flip {
    Lower,
    VacuumOn,
    Lift,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Laser {
    Prepare(Face),
    StartScan(Face),
    FinishScan(Face),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Accepted,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Logic {
    BeginBatch,
    PlanPickup(PlanPickup),
    RecordPicked(String),
    RemeasureInputStack(String),
    UpdatePlanningScene(UpdatePlanningScene),
    RecordPlaced(String, Outcome),
    CloseBatch,
    ReturnUnpickedPlateToInput,
}

/// Plans the next pickup. `None` takes the freshest photo the logic holds and is refused
/// when it holds none fresh enough.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanPickup {
    pub photo_id: Option<String>,
}

/// `with_next_pickup`: the scene also carries the next plate's pickup scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdatePlanningScene {
    pub with_next_pickup: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhotographPallet;

#[derive(Debug, Clone, PartialEq)]
pub struct FinishScan(pub Face);

#[derive(Debug, Clone, PartialEq)]
pub struct Inspect(pub Face);

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Robot(Robot),
    Slide(Slide),
    Flip(Flip),
    Laser(Laser),
    Ai(Inspect),
    Logic(Logic),
    PalletCamera(PhotographPallet),
}

impl Command {
    /// `target.op` as in the interface map, with the stage for a prepared stage.
    pub fn op(&self) -> String {
        let op = match self {
            Command::Robot(Robot::ConfirmEmptyAtHome) => "confirm_home",
            Command::Robot(Robot::PreparedStage { stage, .. }) => {
                return format!("robot_controller.prepared_stage:{}", stage.name());
            }
            Command::Slide(Slide::MoveToScanStart(_)) => "move_to_scan_start",
            Command::Slide(Slide::ReturnToLoad(_)) => "return_to_load",
            Command::Slide(Slide::BlowOffStart(_)) => "release_begin",
            Command::Slide(Slide::BlowOffStop) => "release_end",
            Command::Flip(Flip::Lower) => "lower",
            Command::Flip(Flip::VacuumOn) => "vacuum_on",
            Command::Flip(Flip::Lift) => "lift",
            Command::Laser(Laser::Prepare(_)) => "preconfigure",
            Command::Laser(Laser::StartScan(_)) => "start_scan",
            Command::Laser(Laser::FinishScan(_)) => "finish_scan",
            Command::Ai(Inspect(_)) => "inspect",
            Command::Logic(Logic::BeginBatch) => "begin_batch",
            Command::Logic(Logic::PlanPickup(_)) => "begin_plate",
            Command::Logic(Logic::RecordPicked(_)) => "mark_picked",
            Command::Logic(Logic::RemeasureInputStack(_)) => "source_observable",
            Command::Logic(Logic::UpdatePlanningScene(UpdatePlanningScene { with_next_pickup: false })) => "refresh_scene",
            Command::Logic(Logic::UpdatePlanningScene(UpdatePlanningScene { with_next_pickup: true })) => "refresh_scene_ahead",
            Command::Logic(Logic::RecordPlaced(..)) => "finish_place",
            Command::Logic(Logic::CloseBatch) => "finalize",
            Command::Logic(Logic::ReturnUnpickedPlateToInput) => "withdraw_unpicked",
            Command::PalletCamera(PhotographPallet) => "observe",
        };
        let target = match self {
            Command::Robot(_) => "robot_controller",
            Command::Slide(_) => "slide_controller",
            Command::Flip(_) => "flip_controller",
            Command::Laser(_) => "laser_detector",
            Command::Ai(_) => "ai_detector",
            Command::Logic(_) => "logic",
            Command::PalletCamera(_) => "pallet_camera",
        };
        format!("{target}.{op}")
    }
}

/// A command the recipe can send, and the value its reply carries.
pub trait Request {
    type Output;
    fn into_command(self) -> Command;
    /// `None` when the reply does not carry `Output`.
    fn output(reply: Reply) -> Option<Self::Output>;
}

macro_rules! requests_without_result {
    ($($target:ident),*) => {$(
        impl Request for $target {
            type Output = ();
            fn into_command(self) -> Command {
                Command::$target(self)
            }
            fn output(_: Reply) -> Option<()> {
                Some(())
            }
        }
    )*};
}
requests_without_result!(Robot, Slide, Flip, Laser, Logic);

macro_rules! request_with_result {
    ($request:ident => $output:ident, |$this:ident| $command:expr) => {
        impl Request for $request {
            type Output = $output;
            fn into_command(self) -> Command {
                let $this = self;
                $command
            }
            fn output(reply: Reply) -> Option<$output> {
                match reply {
                    Reply::$output(value) => Some(value),
                    _ => None,
                }
            }
        }
    };
}
request_with_result!(PlanPickup => Plate, |this| Command::Logic(Logic::PlanPickup(this)));
request_with_result!(UpdatePlanningScene => Scene, |this| Command::Logic(Logic::UpdatePlanningScene(this)));
request_with_result!(PhotographPallet => PalletPhoto, |this| Command::PalletCamera(this));
request_with_result!(FinishScan => Receipt, |this| Command::Laser(Laser::FinishScan(this.0)));
request_with_result!(Inspect => Receipt, |this| Command::Ai(this));

/// Sends a command to its module and resolves with the module's reply. The ROS
/// implementation would map each variant to the action the interface map names.
pub trait Devices {
    fn send(&self, cmd: Command) -> impl Future<Output = Result<Reply, String>>;
}
