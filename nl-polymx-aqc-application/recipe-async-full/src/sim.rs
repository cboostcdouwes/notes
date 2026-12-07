//! A simulated cell: each command takes plausible time, updates the status signals and
//! replies with its result. Every command is recorded in order, so tests can also assert the
//! command trace. Under tokio's paused clock a batch finishes in milliseconds.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;
use tokio::time::sleep;

use crate::dsl::secs;
use crate::machine::PackmlState::Resetting;
use crate::machine::*;

/// The `nth` command (counted from 1) with this `Command::op` fails or never replies.
#[derive(Clone, Copy)]
pub struct Failure {
    pub op: &'static str,
    pub nth: u32,
    pub stall: bool,
}

#[cfg(test)]
impl Failure {
    pub fn refuse(op: &'static str, nth: u32) -> Self {
        Self { op, nth, stall: false }
    }
    pub fn stall(op: &'static str, nth: u32) -> Self {
        Self { op, nth, stall: true }
    }
}

#[derive(Clone, Default)]
pub struct SimConfig {
    /// Plates on the input stacks.
    pub plates: u32,
    /// Where the robot's reset leaves the arm; `confirm_home` refuses elsewhere.
    pub arm_home_after_reset: bool,
    /// The robot never publishes a status message.
    pub robot_silent: bool,
    pub failure: Option<Failure>,
    /// Every pallet observation carries this error code.
    pub observation_error_code: i32,
    /// The Sled runs through the scan window without the laser seeing it open.
    pub sled_passes_window: bool,
}

#[derive(Default)]
struct State {
    plates_left: u32,
    plates_placed: u32,
    /// The logic holds a usable photo it has not planned a plate from.
    photo_fresh: bool,
    observations: u32,
    plates_begun: u32,
    scenes: u32,
    sent: HashMap<String, u32>,
    trace: Vec<String>,
}

#[derive(Clone)]
pub struct Sim {
    world: Arc<watch::Sender<World>>,
    state: Arc<Mutex<State>>,
    config: SimConfig,
}

impl Sim {
    /// Starts the modules' reset hooks; their status messages arrive 2 s later.
    pub fn start(config: SimConfig) -> (Self, watch::Receiver<World>) {
        let (tx, rx) = watch::channel(World::default());
        let state = State { plates_left: config.plates, ..Default::default() };
        let sim = Self { world: Arc::new(tx), state: Arc::new(Mutex::new(state)), config };
        let reset = sim.clone();
        tokio::spawn(async move {
            sleep(secs(2)).await;
            reset.world.send_modify(|w| {
                if !reset.config.robot_silent {
                    w.robot = Some(RobotStatus { state_complete: Some(Resetting), ..Default::default() });
                }
                w.slide = Some(SlideStatus {
                    state_complete: Some(Resetting),
                    at_load_position: true,
                    ..Default::default()
                });
                w.flip = Some(FlipStatus { state_complete: Some(Resetting), at_down: true, ..Default::default() });
                w.logic = Some(LogicStatus { input_stacks_measured: true, plates_remaining: reset.config.plates, ..Default::default() });
            });
        });
        (sim, rx)
    }

    #[cfg(test)]
    /// Every command received so far, as `Command::op`, in order.
    pub fn trace(&self) -> Vec<String> {
        self.state.lock().unwrap().trace.clone()
    }

    pub fn plates_placed(&self) -> u32 {
        self.state.lock().unwrap().plates_placed
    }

    #[cfg(test)]
    pub fn world(&self) -> World {
        self.world.borrow().clone()
    }

    /// Records `op` and returns how many times it has been sent, this one included.
    fn record(&self, op: &str) -> u32 {
        let mut state = self.state.lock().unwrap();
        state.trace.push(op.to_owned());
        let count = state.sent.entry(op.to_owned()).or_default();
        *count += 1;
        *count
    }

    fn robot(&self, f: impl FnOnce(&mut RobotStatus)) {
        self.world.send_modify(|w| f(w.robot.get_or_insert_with(Default::default)));
    }
    fn slide(&self, f: impl FnOnce(&mut SlideStatus)) {
        self.world.send_modify(|w| f(w.slide.get_or_insert_with(Default::default)));
    }
    fn flip(&self, f: impl FnOnce(&mut FlipStatus)) {
        self.world.send_modify(|w| f(w.flip.get_or_insert_with(Default::default)));
    }
    fn logic(&self, f: impl FnOnce(&mut LogicStatus)) {
        self.world.send_modify(|w| f(w.logic.get_or_insert_with(Default::default)));
    }

    async fn prepared_stage(&self, stage: Stage) {
        let leave_station = |r: &mut RobotStatus| {
            r.waiting_at = StationWait::None;
            r.clear_of_sled_path = false;
            r.clear_of_flipper_path = false;
        };
        match stage {
            Stage::PickupToSled | Stage::WaitAToFlipperPickup | Stage::WaitBToSledPickup => {
                self.robot(leave_station);
                sleep(secs(30)).await;
                if stage != Stage::WaitBToSledPickup {
                    self.slide(|s| s.vacuum_on = true);
                }
            }
            // Clear of the rail 10 s in, at WAIT_A 15 s later.
            Stage::SledToWaitA => {
                sleep(secs(10)).await;
                self.robot(|r| {
                    r.waiting_at = StationWait::ClearOfSledRail;
                    r.clear_of_sled_path = true;
                });
                sleep(secs(15)).await;
                self.robot(|r| {
                    r.waiting_at = StationWait::WaitA;
                    r.clear_of_flipper_path = true;
                });
            }
            // Admitted at WAIT_B 5 s before the stage returns.
            Stage::SledToWaitB => {
                sleep(secs(15)).await;
                self.robot(|r| {
                    r.waiting_at = StationWait::WaitB;
                    r.clear_of_sled_path = true;
                });
                sleep(secs(5)).await;
            }
            Stage::FlipperToSled => sleep(secs(30)).await,
            Stage::SledToOutput | Stage::OutputToHome => {
                self.robot(leave_station);
                sleep(secs(40)).await;
            }
        }
    }

    /// The Sled returns through the scan window: open 3 s in, for 5 s; at the load end 4 s later.
    async fn return_to_load(&self) {
        self.slide(|s| s.cycle_stage = CycleStage::Returning);
        sleep(secs(3)).await;
        let passes = self.config.sled_passes_window;
        self.slide(|s| if passes { s.scan_window_passed = true } else { s.scan_window_open = true });
        sleep(secs(5)).await;
        self.slide(|s| s.scan_window_open = false);
        sleep(secs(4)).await;
        self.slide(|s| {
            s.cycle_stage = CycleStage::Done;
            s.at_load_position = true;
        });
    }

    fn begin_plate(&self, photo_id: Option<String>) -> Result<Reply, String> {
        let mut state = self.state.lock().unwrap();
        if photo_id.is_none() && !state.photo_fresh {
            return Err("no pallet observation fresh enough".into());
        }
        state.photo_fresh = false;
        state.plates_begun += 1;
        let n = state.plates_begun;
        Ok(Reply::Plate(Plate {
            uuid: format!("plate-{n}"),
            source_slot: 1,
            dest_slot: 1,
            thickness_mm: 1.2,
            pickup_scene: Scene(format!("pickup-scene-{n}")),
        }))
    }
}

impl Devices for Sim {
    async fn send(&self, cmd: Command) -> Result<Reply, String> {
        let op = cmd.op();
        let nth = self.record(&op);
        if let Some(failure) = self.config.failure
            && failure.op == op
            && failure.nth == nth
        {
            if failure.stall {
                std::future::pending::<()>().await;
            }
            sleep(secs(1)).await;
            return Err(format!("simulated failure of {op}"));
        }
        match cmd {
            Command::Robot(Robot::ConfirmEmptyAtHome) => {
                if !self.config.arm_home_after_reset {
                    return Err("the arm is not parked at HOME".into());
                }
            }
            Command::Robot(Robot::PreparedStage { stage, .. }) => self.prepared_stage(stage).await,
            Command::Slide(Slide::MoveToScanStart(_)) => {
                self.slide(|s| {
                    s.cycle_stage = CycleStage::Moving;
                    s.at_load_position = false;
                    s.scan_window_open = false;
                    s.scan_window_passed = false;
                });
                sleep(secs(8)).await;
                self.slide(|s| s.cycle_stage = CycleStage::AtScanStart);
            }
            Command::Slide(Slide::ReturnToLoad(_)) => self.return_to_load().await,
            Command::Slide(Slide::BlowOffStart(_)) => self.slide(|s| s.vacuum_on = false),
            Command::Slide(Slide::BlowOffStop) => {}
            Command::Flip(Flip::Lower) => {
                self.flip(|f| f.at_up = false);
                sleep(secs(2)).await;
                self.flip(|f| f.at_down = true);
            }
            Command::Flip(Flip::Lift) => {
                self.flip(|f| f.at_down = false);
                sleep(secs(2)).await;
                self.flip(|f| f.at_up = true);
            }
            Command::Flip(Flip::VacuumOn) => self.flip(|f| f.vacuum_on = true),
            Command::Laser(Laser::Prepare(_)) => sleep(secs(5)).await,
            Command::Laser(Laser::StartScan(_)) => sleep(secs(1)).await,
            Command::Laser(Laser::FinishScan(face)) => {
                sleep(secs(5)).await;
                return Ok(Reply::Receipt(Receipt(format!("laser/{}-{}.json", face.plate_uuid, face.topside))));
            }
            Command::Ai(Inspect(face)) => {
                sleep(secs(4)).await;
                return Ok(Reply::Receipt(Receipt(format!("ai/{}-{}.json", face.plate_uuid, face.topside))));
            }
            Command::PalletCamera(PhotographPallet) => {
                sleep(secs(3)).await;
                let error_code = self.config.observation_error_code;
                let mut state = self.state.lock().unwrap();
                state.observations += 1;
                state.photo_fresh = error_code == 0;
                let photo_id = format!("observation-{}", state.observations);
                return Ok(Reply::PalletPhoto(PalletPhoto { photo_id, error_code }));
            }
            Command::Logic(Logic::PlanPickup(PlanPickup { photo_id })) => return self.begin_plate(photo_id),
            Command::Logic(Logic::UpdatePlanningScene(_)) => {
                let mut state = self.state.lock().unwrap();
                state.scenes += 1;
                return Ok(Reply::Scene(Scene(format!("scene-{}", state.scenes))));
            }
            Command::Logic(Logic::RecordPicked(_)) => {
                let left = {
                    let mut state = self.state.lock().unwrap();
                    state.plates_left -= 1;
                    state.plates_left
                };
                self.logic(|l| l.plates_remaining = left);
            }
            // The source beam samples the input again 1 s later.
            Command::Logic(Logic::RemeasureInputStack(uuid)) => {
                let sim = self.clone();
                tokio::spawn(async move {
                    sleep(secs(1)).await;
                    sim.logic(|l| l.remeasured_after_plate = uuid);
                });
            }
            Command::Logic(Logic::RecordPlaced(..)) => self.state.lock().unwrap().plates_placed += 1,
            Command::Logic(Logic::BeginBatch | Logic::CloseBatch | Logic::ReturnUnpickedPlateToInput) => {}
        }
        Ok(Reply::Done)
    }
}
