//! What a function block is called with: [`Io`] reads and sets any signal, wired or virtual,
//! through the typed handles the configuration gave out.

use crate::convert::Conversion;
use crate::device::{DeviceIo, DeviceSlot, Local};
use ethercat_port::{
    AxisCommand, AxisReading, Limits, Measurement, Quantity, Reading, Reason, TargetId, Value,
};
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

/// A digital input, or any other read-only digital signal: a device's fault, the bus's
/// `exchange_failed`, a virtual signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output(pub(crate) TargetId);
/// An analog input: terminal counts, read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalogInput(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalogOutput(pub(crate) TargetId);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis(pub(crate) TargetId);
/// A measured quantity, such as a distance sensor's reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measured(pub(crate) TargetId);
/// A virtual signal the configuration made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Virtual(pub(crate) TargetId);

macro_rules! handle_id {
    ($($handle:ident),*) => {$(
        impl $handle {
            /// The target behind the handle, to recognise it in a command.
            pub fn id(self) -> TargetId {
                self.0
            }
        }
    )*};
}
handle_id!(Input, Output, AnalogInput, AnalogOutput, Axis, Measured, Virtual);

/// A handle of a signal whose quantities a machine can state limits for: what is commanded.
pub trait Limited: sealed::Handle + Copy {
    #[doc(hidden)]
    fn target(self) -> TargetId;
}

impl Limited for AnalogOutput {
    fn target(self) -> TargetId {
        self.0
    }
}

impl Limited for Axis {
    fn target(self) -> TargetId {
        self.0
    }
}

/// Who takes what is written to a target.
#[derive(Clone, Copy)]
pub(crate) enum Owner {
    Device(usize),
    /// The reading is the whole of it: a virtual signal, the cycle's own `exchange_failed`.
    Reading,
}

#[derive(Clone, Copy)]
pub(crate) struct Binding {
    pub owner: Owner,
    pub local: Local,
}

/// Everything a function's [`Io`] reaches. The cycle borrows it for its own steps and lets go
/// of it around every function call.
pub(crate) struct Core {
    pub period: u64,
    /// Per target, in description order.
    pub readings: Vec<Reading>,
    pub bindings: Vec<Binding>,
    /// Per target, whether its value is the server's own state and so always known.
    pub always_known: Vec<bool>,
    /// Per target, the limits of its quantities as the description shows them.
    pub limits: Vec<Box<[(Quantity, Limits)]>>,
    /// Per target, its conversion with the limits its driver stated. A reading holds the
    /// device's value; a converted target's is converted wherever it is read.
    pub conversions: Vec<Option<(Conversion, Box<[(Quantity, Limits)]>)>>,
    pub devices: Vec<DeviceSlot>,
}

/// Whether every quantity of a value is within the limits stated for it.
fn within(limits: &[(Quantity, Limits)], value: &Value) -> Result<(), Reason> {
    let mut within = true;
    value.quantities(|quantity, amount| {
        let of_quantity = limits.iter().filter(|(of, _)| *of == quantity);
        within &= of_quantity.into_iter().all(|(_, limits)| limits.contains(amount));
    });
    match within {
        true => Ok(()),
        false => Err(Reason::OutOfRange),
    }
}

impl Core {
    /// A target's value as function blocks and clients see it.
    pub fn shown(&self, target: TargetId) -> Value {
        let value = self.readings[usize::from(target)].value;
        match &self.conversions[usize::from(target)] {
            Some((conversion, _)) => conversion.from_device(value),
            None => value,
        }
    }

    /// A value written to a target, as the target's owner takes it. A value outside the
    /// target's limits is rejected; so is one its conversion refuses, and one that is outside
    /// the limits of the target's driver once converted.
    pub fn to_device(&self, target: TargetId, value: Value) -> Result<Value, Reason> {
        within(&self.limits[usize::from(target)], &value)?;
        let Some((conversion, device_limits)) = &self.conversions[usize::from(target)] else {
            return Ok(value);
        };
        let value = conversion.to_device(value, self.readings[usize::from(target)].value)?;
        within(device_limits, &value)?;
        Ok(value)
    }

    /// Writes a value to a target's owner: a device's driver, or the reading itself. A value
    /// [`to_device`](Self::to_device) rejects doesn't reach the owner.
    pub fn write(&mut self, target: TargetId, value: Value) -> Result<(), Reason> {
        let value = self.to_device(target, value)?;
        let Binding { owner, local } = self.bindings[usize::from(target)];
        match owner {
            Owner::Device(device) => {
                let slot = &mut self.devices[device];
                let mut io = DeviceIo {
                    period: self.period,
                    decoding: false,
                    targets: &slot.targets,
                    readings: &mut self.readings,
                };
                slot.device.apply(local, value, &mut io)
            }
            Owner::Reading => {
                self.readings[usize::from(target)].value = value;
                Ok(())
            }
        }
    }
}

/// A function's access to the signals. A read gives the value as it is now in this period: an
/// input as this period's exchange carried it, an output as the next exchange will carry it. A
/// set takes effect at once, passes no `on_command` function, and the last one in a period wins.
pub struct Io {
    pub(crate) core: Rc<RefCell<Core>>,
}

impl Io {
    /// Counts periods since start.
    pub fn period(&self) -> u64 {
        self.core.borrow().period
    }

    pub fn read<H: Read>(&self, handle: H) -> H::Reading {
        handle.read(self)
    }

    pub fn set<H: Set>(&self, handle: H, value: H::Value) -> H::Done {
        handle.set(self, value)
    }

    /// Stops the axis. A function that calls this in every period keeps it stopped, also against
    /// a move a client commands in such a period.
    pub fn stop(&self, axis: Axis) {
        self.write(axis.0, Value::AxisCommand(AxisCommand::Stop))
            .expect("a device takes an axis's stop in every state");
    }

    /// The target's value, and whether it is known: its own state, or carried by this period's
    /// exchange.
    fn value(&self, target: TargetId) -> (Value, bool) {
        let core = self.core.borrow();
        let reading = core.readings[usize::from(target)];
        let known =
            core.always_known[usize::from(target)] || reading.fresh_at == Some(core.period);
        (core.shown(target), known)
    }

    fn write(&self, target: TargetId, value: Value) -> Result<(), Reason> {
        self.core.borrow_mut().write(target, value)
    }
}

mod sealed {
    pub trait Handle {}
}

/// A handle [`Io::read`] takes.
pub trait Read: sealed::Handle + Copy {
    type Reading;
    #[doc(hidden)]
    fn read(self, io: &Io) -> Self::Reading;
}

/// A handle [`Io::set`] takes.
pub trait Set: sealed::Handle + Copy {
    type Value;
    /// What the set returns: nothing where the target takes every value, the device's answer
    /// where it can refuse one.
    type Done;
    #[doc(hidden)]
    fn set(self, io: &Io, value: Self::Value) -> Self::Done;
}

impl sealed::Handle for Input {}
impl sealed::Handle for Output {}
impl sealed::Handle for AnalogInput {}
impl sealed::Handle for AnalogOutput {}
impl sealed::Handle for Axis {}
impl sealed::Handle for Measured {}
impl sealed::Handle for Virtual {}

fn digital(value: Value) -> bool {
    match value {
        Value::Digital(level) => level,
        _ => unreachable!("a digital handle on another kind of target"),
    }
}

impl Read for Input {
    /// `None` while the level is not known: no exchange carried it in this period.
    type Reading = Option<bool>;
    fn read(self, io: &Io) -> Option<bool> {
        let (value, known) = io.value(self.0);
        known.then(|| digital(value))
    }
}

impl Read for Output {
    /// The level the next exchange carries.
    type Reading = bool;
    fn read(self, io: &Io) -> bool {
        digital(io.value(self.0).0)
    }
}

impl Set for Output {
    type Value = bool;
    type Done = ();
    fn set(self, io: &Io, level: bool) {
        io.write(self.0, Value::Digital(level))
            .expect("a device takes either level of a digital output in every state");
    }
}

fn analog(value: Value) -> i16 {
    match value {
        Value::Analog(counts) => counts,
        _ => unreachable!("an analog handle on another kind of target"),
    }
}

impl Read for AnalogInput {
    /// `None` while the counts are not known: no exchange carried them in this period.
    type Reading = Option<i16>;
    fn read(self, io: &Io) -> Option<i16> {
        let (value, known) = io.value(self.0);
        known.then(|| analog(value))
    }
}

impl Read for AnalogOutput {
    /// The counts the next exchange carries.
    type Reading = i16;
    fn read(self, io: &Io) -> i16 {
        analog(io.value(self.0).0)
    }
}

impl Set for AnalogOutput {
    type Value = i16;
    /// The device refuses counts outside the output's range.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, counts: i16) -> Result<(), Reason> {
        io.write(self.0, Value::Analog(counts))
    }
}

impl Read for Axis {
    /// `None` while what the axis reports is not known.
    type Reading = Option<AxisReading>;
    fn read(self, io: &Io) -> Option<AxisReading> {
        match io.value(self.0) {
            (Value::Axis(reading), known) => known.then_some(reading),
            _ => unreachable!("an axis handle on another kind of target"),
        }
    }
}

impl Read for Measured {
    /// `None` while the quantity is not known: no exchange carried it in this period, or the
    /// sensor has no measurement.
    type Reading = Option<Measurement>;
    fn read(self, io: &Io) -> Option<Measurement> {
        match io.value(self.0) {
            (Value::Measurement(measurement), known) => measurement.filter(|_| known),
            _ => unreachable!("a measurement handle on another kind of target"),
        }
    }
}

impl Read for Virtual {
    type Reading = bool;
    fn read(self, io: &Io) -> bool {
        digital(io.value(self.0).0)
    }
}

impl Set for Virtual {
    type Value = bool;
    type Done = ();
    fn set(self, io: &Io, level: bool) {
        io.write(self.0, Value::Digital(level))
            .expect("a virtual signal takes either level");
    }
}

/// A sequence's own [`Io`], which it keeps across periods, with the means to wait for a later
/// one.
pub struct SequenceIo(pub(crate) Io);

impl std::ops::Deref for SequenceIo {
    type Target = Io;
    fn deref(&self) -> &Io {
        &self.0
    }
}

impl SequenceIo {
    /// Returns in the next period.
    pub fn next_cycle(&self) -> NextCycle {
        NextCycle { waited: false }
    }

    /// Returns `count` periods later.
    pub async fn wait_cycles(&self, count: u32) {
        for _ in 0..count {
            self.next_cycle().await;
        }
    }

    /// Returns in the first period in which `condition` holds, this one included.
    pub async fn until(&self, condition: impl Fn(&Io) -> bool) {
        while !condition(&self.0) {
            self.next_cycle().await;
        }
    }
}

/// Suspends a sequence until the cycle polls it again.
pub struct NextCycle {
    waited: bool,
}

impl Future for NextCycle {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.waited {
            Poll::Ready(())
        } else {
            self.waited = true;
            Poll::Pending
        }
    }
}
