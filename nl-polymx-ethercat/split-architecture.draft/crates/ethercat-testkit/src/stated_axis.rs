//! An axis without a drive, for what the cycle does with any axis: it has the features a test gives it,
//! reads what the test states, and notes the commands that reach it. It accepts every command, and none
//! changes what it reads unless the test says so. What a function block does with an axis is tested on a simulated drive.

use ethercat_port::{AxisFeature, AxisState, Reason, Value};
use ethercat_realtime::{
    ABORT_NO_OBJECT, AxisReading, AxisTargetSetup, Binder, Capabilities, Config, Device, DeviceIo, DriveCommand,
    Factory, Identity, Local, MoveRates, Signal, SimDevice, drive_command,
};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const MODEL: &str = "STATED_AXIS";

struct Stated {
    features: &'static [AxisFeature],
    reading: Option<AxisReading>,
    once_commanded: Option<AxisReading>,
    given: Vec<(DriveCommand, Option<MoveRates>)>,
}

/// The driver, the device behind it and the test's hold on both: every clone is the same axis.
#[derive(Clone)]
pub struct StatedAxis(Arc<Mutex<Stated>>);

impl StatedAxis {
    /// It reports nothing until it is told what it [`reads`](Self::reads).
    pub fn with(features: &'static [AxisFeature]) -> StatedAxis {
        StatedAxis(Arc::new(Mutex::new(Stated { features, reading: None, once_commanded: None, given: Vec::new() })))
    }

    fn stated(&self) -> MutexGuard<'_, Stated> {
        self.0.lock().expect("no holder panics")
    }

    /// Adds the axis to a machine, on a device of its own of which the ring has a clone; or more axes,
    /// which all read the same.
    pub fn add_to(&self, config: &mut Config, position: u16, names: &[&str]) {
        let signals = names.iter().map(|name| Signal::new(name, ())).collect();
        config.device(position, MODEL, self.clone(), (), signals);
    }

    /// What it reads from the next exchange on.
    pub fn reads(&self, reading: AxisReading) {
        self.stated().reading = Some(reading);
    }

    /// What it reads as it accepts the next command, and from then on.
    pub fn reads_once_commanded(&self, reading: AxisReading) {
        self.stated().once_commanded = Some(reading);
    }

    /// As at its start.
    pub fn reports_nothing(&self) {
        self.stated().reading = None;
    }

    /// The commands that reached it since this was asked last, each with what a move is made with.
    pub fn given(&self) -> Vec<(DriveCommand, Option<MoveRates>)> {
        std::mem::take(&mut self.stated().given)
    }
}

impl Factory for StatedAxis {
    type Config = ();
    type Wiring = ();

    fn models(&self) -> Vec<&'static str> {
        vec![MODEL]
    }

    fn bind(&self, _: &str, _: (), binder: &mut Binder<()>) -> Result<Box<dyn Device>, String> {
        for entry in binder.entries() {
            binder.output(entry, Value::Axis(AxisState::NotHomed))?;
        }
        Ok(Box::new(self.clone()))
    }
}

impl Device for StatedAxis {
    fn configure_axis(&mut self, _: Local, _: &AxisTargetSetup) -> Result<Capabilities, String> {
        let mut capabilities = Capabilities::default();
        capabilities.features = self.stated().features;
        Ok(capabilities)
    }

    fn decode(&mut self, _: &[u8], io: &mut DeviceIo) {
        if let Some(reading) = self.stated().reading {
            io.set_axis(0, reading);
        }
    }

    fn apply(&mut self, _: Local, value: Value, io: &mut DeviceIo) -> Result<(), Reason> {
        let mut stated = self.stated();
        stated.given.push((drive_command(value)?, io.move_rates()));
        if let Some(reading) = stated.once_commanded.take() {
            stated.reading = Some(reading);
            io.set_axis(0, reading);
        }
        Ok(())
    }
}

impl SimDevice for StatedAxis {
    fn identity(&self) -> Identity {
        Identity { name: MODEL.into(), vendor: 1, product: 1, revision: 1 }
    }

    /// One byte in, by which an exchange tells whether the device is there.
    fn image_sizes(&self) -> (usize, usize) {
        (1, 0)
    }

    fn sdo_read(&mut self, _: u16, _: u8) -> Result<Vec<u8>, u32> {
        Err(ABORT_NO_OBJECT)
    }

    fn exchange(&mut self, _: &[u8], _: &mut [u8], _: Duration) {}
}
