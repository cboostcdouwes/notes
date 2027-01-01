//! A drive of one or more [axes](crate::axis) behind the device interface: what its axes do with
//! the interface is the same for every model. A model gives a [`Drive`].

use crate::axis::{Axis, CONDITIONS, Model, Stated};
use crate::limits::{highest, highest_acceleration, most_torque, travel};
use crate::objects::{IfRefused, Setting, setting};
use crate::process_data::{Entry, ProcessData};
use ethercat_port::{AxisCommand, Limits, Quantity, Reason, Value, axis_condition};
use ethercat_realtime::{
    AxisReading, AxisTargetSetup, Binder, Capabilities, Device, DeviceIo, Entry as Signal, Homing, HomingMethod, Local,
    Moment, Startup, drive_command,
};

/// One drive model: its process data, its start, and what only it can check.
pub(crate) trait Drive: Clone + Send + 'static {
    const MODEL: &'static Model;
    /// Per axis, in the order of the mapping. The last `OPTIONAL` reported entries are left out
    /// where the drive refuses them.
    const RECEIVED: &'static [Entry];
    const REPORTED: &'static [Entry];
    const OPTIONAL: usize = 0;
    /// Whether the driver gives the drive a position window.
    const TAKES_A_WINDOW: bool;

    /// The key of an axis's signal that states when a mechanical stop counts as found.
    const STOP_KEY: &'static str;

    /// Whether the signal of an axis states when a mechanical stop counts as found.
    fn finds_a_stop(&self, axis: usize) -> bool;

    /// The drive's steps of a torque for the rated torque of an axis's motor, where it is known.
    fn rated_torque(&self, axis: usize) -> Option<u16>;

    /// What else the drive cannot take of an axis's homing, whose method has its name.
    fn check_homing(&self, _axis: usize, _homing: &Homing<u32>) -> Result<(), String> {
        Ok(())
    }

    /// Before anything is written.
    fn identify(&self, _bus: &mut dyn Startup) -> Result<(), String> {
        Ok(())
    }

    /// Gives the drive its settings, those of each axis with a signal among them. Whether each
    /// axis's hold.
    fn set_up(&self, bus: &mut dyn Startup, axes: &[Option<Setup>]) -> Result<Vec<bool>, String>;

    fn before_safe_op(&self, _bus: &mut dyn Startup) -> Result<(), String> {
        Ok(())
    }
}

/// What the machine states of an axis that its drive is given at the start.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Setup {
    /// The drive's number for the method, and the homing with the method's name.
    pub method: i8,
    pub homing: Homing<u32>,
    pub travel: Option<(i32, i32)>,
    pub window: Option<u32>,
    pub most_torque: Option<u16>,
}

impl Setup {
    /// The objects CiA 402 has for a homing and for the software position limits, where the drive
    /// is given `travel`.
    pub fn settings(&self, model: &Model, homing_speeds: IfRefused, travel: Option<(i32, i32)>) -> Vec<Setting> {
        let speed = |speed: u32| speed * model.speed_steps;
        let homing = self.homing;
        let mut settings = vec![
            setting(0x6098, 0, self.method, "homing method"),
            setting(0x6099, 1, speed(homing.switch_speed), "homing speed to the switch").or(homing_speeds),
        ];
        let zero_speed = homing.zero_speed.map(speed);
        settings.extend(
            zero_speed.map(|speed| setting(0x6099, 2, speed, "homing speed to the reference").or(homing_speeds)),
        );
        let acceleration = homing.acceleration.map(|acceleration| acceleration / model.acceleration_step);
        settings.extend(acceleration.map(|value| setting(0x609A, 0, value, "homing acceleration")));
        if let Some((min, max)) = travel {
            settings.push(setting(0x607D, 1, min, "software position limit"));
            settings.push(setting(0x607D, 2, max, "software position limit"));
        }
        settings
    }
}

/// One axis of a drive.
#[derive(Clone)]
pub(crate) struct Slot {
    axis: Axis,
    /// `None` for an axis without a signal, which is mapped and read but never powered.
    target: Option<Local>,
    /// In the order of [`CONDITIONS`]; of an axis without a signal only the drive's fault.
    conditions: Vec<Local>,
    setup: Option<Setup>,
}

impl Slot {
    /// Declares the axis of a signal with what it has on every drive: speeds from 1 up, because
    /// zero would latch a setpoint the drive can never reach, accelerations from the lowest its
    /// objects take, and what its fault codes mean. The highest of each is the machine's to
    /// state: a highest declared here would stand in for one the machine left out.
    pub fn declare<W>(
        binder: &mut Binder<W>,
        signal: Signal<W>,
        model: &'static Model,
    ) -> Result<(Slot, Local), String> {
        let target = binder.output(signal, Value::Axis(AxisReading::INITIAL.state))?;
        let from = |min: u32| Limits { min: Some(min.into()), max: None };
        binder.limit(target, Quantity::Speed, from(1));
        binder.limit(target, Quantity::Acceleration, from(model.acceleration_step));
        binder.codes(target, model.fault_codes);
        let conditions = CONDITIONS.map(|code| binder.condition_of(target, code)).to_vec();
        let axis = Axis::new(model, binder.period());
        Ok((Slot { axis, target: Some(target), conditions, setup: None }, target))
    }

    /// The `number`th axis, counted from 1, that no signal is wired to.
    pub fn without_signal<W>(binder: &mut Binder<W>, number: usize, model: &'static Model) -> Slot {
        let fault = binder.condition(&format!("axis_{number}.{}", axis_condition::DRIVE_FAULT));
        let axis = Axis::new(model, binder.period());
        Slot { axis, target: None, conditions: vec![fault], setup: None }
    }
}

#[derive(Clone)]
pub(crate) struct Drives<D> {
    drive: D,
    axes: Vec<Slot>,
    process_data: ProcessData,
}

impl<D: Drive> Drives<D> {
    pub fn new(drive: D, axes: Vec<Slot>) -> Drives<D> {
        let process_data = ProcessData { received: D::RECEIVED.to_vec(), reported: D::REPORTED.to_vec() };
        Drives { drive, axes, process_data }
    }

    /// What the machine states of an axis, where the drive can take it.
    fn setup(&self, axis: usize, stated: &AxisTargetSetup) -> Result<Setup, String> {
        let model = D::MODEL;
        let mut homing = stated.homing.ok_or("the machine states no homing for the axis")?;
        let method = model.homing.number(homing.method)?;
        // Also one stated by the drive's number is judged by its name.
        homing.method = model.homing.method(method);
        let named = homing.method;
        match (homing.zero_speed.is_some(), (model.uses_zero_speed)(named)) {
            (false, true) => {
                return Err(format!("its homing needs a zero_speed: {named:?} searches a reference point"));
            }
            (true, false) => {
                return Err(format!("its homing takes no zero_speed: {named:?} searches no reference point"));
            }
            _ => {}
        }
        let speeds = [Some(homing.switch_speed), homing.zero_speed];
        if let Some(speed) = speeds.into_iter().flatten().find(|speed| !(1..=model.highest_speed).contains(speed)) {
            return Err(format!("a homing speed of {speed} is outside 1..={}", model.highest_speed));
        }
        if homing.acceleration.is_some_and(|acceleration| acceleration < model.acceleration_step) {
            return Err(format!("the homing acceleration is below {}", model.acceleration_step));
        }
        // When a mechanical stop counts as found is stated for the methods that drive into one.
        match (self.drive.finds_a_stop(axis), matches!(named, HomingMethod::Stop { .. })) {
            (false, true) => return Err(format!("its homing needs {}: {named:?} drives into the stop", D::STOP_KEY)),
            (true, false) => return Err(format!("its homing takes no {}: {named:?} drives into no stop", D::STOP_KEY)),
            _ => {}
        }
        self.drive.check_homing(axis, &homing)?;
        match stated.position_window {
            Some(_) if !D::TAKES_A_WINDOW => return Err("its drive takes no position_window".into()),
            None | Some(0) if D::TAKES_A_WINDOW => {
                return Err("it needs a position_window of at least one of the drive's units".into());
            }
            _ => {}
        }
        if let Some(speed) = highest(stated.limits, Quantity::Speed, "speed")?
            && speed > model.highest_speed
        {
            return Err(format!("the highest speed {speed} is above the drive's {}", model.highest_speed));
        }
        Ok(Setup {
            method,
            homing,
            travel: travel(stated.limits)?,
            window: stated.position_window,
            most_torque: most_torque(stated.limits)?,
        })
    }

    fn publish(slot: &Slot, io: &mut DeviceIo) {
        if let Some(target) = slot.target {
            io.set_axis(target, slot.axis.reading());
        }
    }
}

impl<D: Drive> Device for Drives<D> {
    fn configure_axis(&mut self, target: Local, stated: &AxisTargetSetup) -> Result<Capabilities, String> {
        let number = self.axes.iter().position(|slot| slot.target == Some(target));
        let number = number.expect("the start configures only declared axes");
        let setup = self.setup(number, stated)?;
        let slot = &mut self.axes[number];
        let rated_torque = self.drive.rated_torque(number);
        slot.axis.state(Stated {
            keeps_reference: stated.keeps_reference,
            highest_acceleration: highest_acceleration(stated.limits)? / D::MODEL.acceleration_step,
            window: setup.window,
            rated_torque,
        });
        slot.setup = Some(setup);
        let mut capabilities = Capabilities::default();
        capabilities.keeps_reference = true;
        // A torque is the last feature of a model that has it.
        let features = D::MODEL.features;
        capabilities.features = if rated_torque.is_some() { features } else { &features[..features.len() - 1] };
        Ok(capabilities)
    }

    fn startup(&mut self, moment: Moment, bus: &mut dyn Startup) -> Result<(), String> {
        match moment {
            Moment::PreOp => {
                self.drive.identify(bus)?;
                self.process_data.map(bus, self.axes.len(), D::OPTIONAL)?;
                let setups: Vec<_> = self.axes.iter().map(|slot| slot.setup).collect();
                let hold = self.drive.set_up(bus, &setups)?;
                for (slot, holds) in self.axes.iter_mut().zip(hold) {
                    slot.axis.setup_verified = holds;
                }
                Ok(())
            }
            Moment::BeforeSafeOp => {
                self.drive.before_safe_op(bus)?;
                let (inputs, outputs) = self.process_data.image();
                bus.expect_image(self.axes.len() * inputs, self.axes.len() * outputs)
            }
            _ => Ok(()),
        }
    }

    fn decode(&mut self, inputs: &[u8], io: &mut DeviceIo) {
        let (bytes, _) = self.process_data.image();
        for (slot, image) in self.axes.iter_mut().zip(inputs.chunks_exact(bytes)) {
            slot.axis.period(self.process_data.unpack(image));
            for (condition, present) in slot.conditions.iter().zip(slot.axis.conditions()) {
                if present { io.raise(*condition) } else { io.clear(*condition) }
            }
            if let Some(target) = slot.target
                && !slot.axis.keeps_to_its_move()
            {
                io.drop_move_end(target);
            }
            Self::publish(slot, io);
        }
    }

    fn apply(&mut self, target: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let slot = self.axes.iter_mut().find(|slot| slot.target == Some(target));
        let slot = slot.expect("the cycle applies only to declared targets");
        slot.axis.command(drive_command(value)?, io.move_rates())?;
        Self::publish(slot, io);
        Ok(())
    }

    /// While the exchange fails nothing reaches the drive, so an axis accepts only what makes it
    /// stand or powerless: the first exchange after the failure then carries that, and not the
    /// interrupted move.
    fn accepts_without_exchange(&self, _target: Local, value: &Value) -> bool {
        matches!(value, Value::AxisCommand(AxisCommand::Stop | AxisCommand::Disable))
    }

    fn encode(&mut self, outputs: &mut [u8]) {
        let (_, bytes) = self.process_data.image();
        for (slot, image) in self.axes.iter_mut().zip(outputs.chunks_exact_mut(bytes)) {
            self.process_data.pack(&slot.axis.send(), image);
        }
    }
}
