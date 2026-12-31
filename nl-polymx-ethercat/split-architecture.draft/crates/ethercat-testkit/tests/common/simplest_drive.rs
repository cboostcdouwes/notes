//! The simplest drive there is, with its driver: it starts, brakes and is switched off as it is told.

use ethercat_port::{AxisCommand, AxisFeature, AxisRefusal, AxisState, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisReading, AxisTargetSetup, Binder, Capabilities, Device, DeviceIo, Factory, Identity, Local,
    SimDevice, drive_command,
};
use std::time::Duration;

pub const MODEL: &str = "SIMPLEST";
pub const PERIOD: Duration = Duration::from_millis(1);

/// What the drive is told in the first byte. The position to move to is behind it.
const POWER: u8 = 1;
/// In one exchange only, which starts the move.
pub const START: u8 = 2;
const BRAKE: u8 = 4;

/// How far a move gets in a period. A braking drive gets one less far in every period, so it
/// brakes for longer than the server takes to find that a ring can be set up again, and for less
/// than the second in which an axis has to slow down.
pub const SPEED: i32 = 960;
#[derive(Clone, Default)]
pub struct Driver {
    told: u8,
    /// Where the last move ends, until the axis is stopped or switched off.
    move_end: Option<i32>,
    stands_at: i32,
}

impl Factory for Driver {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.output(entry, Value::Axis(AxisState::Disabled))?;
        }
        Ok(Box::new(self.clone()))
    }
}

impl Device for Driver {
    fn configure_axis(&mut self, _axis: Local, _setup: &AxisTargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = &[AxisFeature::Positioning, AxisFeature::RelativePositioning];
        Ok(capabilities)
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        let number = |at: usize| i32::from_le_bytes(inputs[at..at + 4].try_into().unwrap());
        let (position, speed) = (number(1), number(5));
        self.stands_at = position;
        let state = match (inputs[0], speed) {
            (0, _) => AxisState::Disabled,
            (_, 0) => AxisState::Idle,
            _ => AxisState::Moving,
        };
        io.set_axis(0, AxisReading { state, position, speed, referenced: true, ..AxisReading::INITIAL });
    }

    fn apply(&mut self, _target: Local, value: Value, _io: &mut DeviceIo) -> Result<(), Reason> {
        let is_on = self.told & POWER != 0;
        self.told = match drive_command(value)? {
            AxisCommand::Enable if is_on => return Ok(()),
            AxisCommand::Enable => POWER | BRAKE,
            AxisCommand::Disable => 0,
            AxisCommand::Stop => self.told & POWER | BRAKE,
            AxisCommand::MoveTo { .. } | AxisCommand::MoveBy { .. } if !is_on => {
                return Err(Reason::Axis(AxisRefusal::NotEnabled));
            }
            AxisCommand::MoveTo { position, .. } => self.starts_a_move_to(position),
            AxisCommand::MoveBy { distance } => {
                self.starts_a_move_to(self.move_end.unwrap_or(self.stands_at) + distance)
            }
            _ => return Err(Reason::NoSuchCommand),
        };
        if self.told & START == 0 {
            self.move_end = None;
        }
        Ok(())
    }

    fn accepts_without_exchange(&self, _target: Local, value: &Value) -> bool {
        *value == Value::AxisCommand(AxisCommand::Stop)
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        outputs[0] = self.told;
        outputs[1..].copy_from_slice(&self.move_end.unwrap_or(0).to_le_bytes());
        self.told &= !START;
    }
}

impl Driver {
    fn starts_a_move_to(&mut self, end: i32) -> u8 {
        self.move_end = Some(end);
        POWER | START
    }
}

/// The drive, which moves its axis at one speed whatever its driver asks for.
#[derive(Default)]
pub struct Drive {
    pub powered: bool,
    brakes: bool,
    pub position: i32,
    end: i32,
    /// Without a sign.
    pub speed: i32,
    /// Its power stage went off while the axis moved.
    pub was_cut_off: bool,
}

impl Drive {
    fn switch_off(&mut self) {
        self.was_cut_off |= self.speed != 0;
        (self.powered, self.speed) = (false, 0);
    }

    fn advance(&mut self, period: Duration) {
        for _ in 0..period.as_millis() / PERIOD.as_millis() {
            if self.brakes {
                self.speed = (self.speed - 1).max(0);
            }
            self.position += (self.end - self.position).clamp(-self.speed, self.speed);
            if self.position == self.end {
                self.speed = 0;
            }
        }
    }
}

impl SimDevice for Drive {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.into(), vendor: 1, product: 1, revision: 1 }
    }

    fn image_sizes(&self) -> (usize, usize) {
        (9, 5)
    }

    fn sdo_read(&mut self, _index: u16, _sub: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn enter_pre_op(&mut self) {
        self.switch_off();
    }

    fn lose_supply(&mut self) {
        self.switch_off();
    }

    fn exchange(&mut self, outputs: &[u8], inputs: &mut [u8], period: Duration) {
        let told = |bit| outputs[0] & bit != 0;
        match told(POWER) {
            true => self.powered = true,
            false => self.switch_off(),
        }
        self.brakes = told(BRAKE);
        if told(START) {
            self.end = i32::from_le_bytes(outputs[1..].try_into().unwrap());
            self.speed = SPEED;
        }
        self.advance(period);
        inputs[0] = self.powered.into();
        inputs[1..5].copy_from_slice(&self.position.to_le_bytes());
        inputs[5..].copy_from_slice(&self.speed.to_le_bytes());
    }

    fn without_a_frame(&mut self, passed: Duration) {
        self.advance(passed);
    }
}
