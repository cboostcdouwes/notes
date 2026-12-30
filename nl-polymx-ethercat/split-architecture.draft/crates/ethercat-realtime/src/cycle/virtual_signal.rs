//! Virtual signals: signals no terminal backs, which function blocks and clients talk to each
//! other through. To the cycle one is a target whose reading is the whole of it.

use super::io::{Output, SignalValue};
use super::target::Target;
use crate::start::config::Config;
use ethercat_port::{Limits, Quantity, TargetId, TargetInfo, TargetKind};
use std::marker::PhantomData;

impl Config {
    /// Makes a signal no terminal backs, starting at `initial`: a level (`bool`), a number
    /// (`f64`), or a whole number (`i32`), which takes no number with decimals. Every function
    /// reads and sets it, and a client reads it.
    pub fn virtual_signal<T: SignalValue>(
        &mut self,
        name: &str,
        initial: T,
    ) -> NewVirtual<'_, T> {
        let first = initial.value();
        let id = self.add(TargetInfo::new(name, TargetKind::of(&first)), first);
        let target = &mut self.targets[usize::from(id)];
        if T::IS_WHOLE {
            target.kept_whole = true;
            target.device_limits = vec![(Quantity::Value, Limits::between(i32::MIN, i32::MAX))];
        }
        NewVirtual { target, handle: Output(id, PhantomData) }
    }

    /// Makes a condition of one of the machine's targets that a function block reports:
    /// something going on about the target, as its own driver reports a fault. A read-only
    /// level named `<target>.<code>`, on while it lasts, described as a part of the target and
    /// with the target's device, so that whoever shows the target's conditions shows this one.
    pub fn condition_of(&mut self, target: TargetId, code: &str) -> Output {
        let of = &self.targets[usize::from(target)].info;
        let (name, device) = (format!("{}.{code}", of.name), of.device);
        let condition = self.virtual_signal(&name, false);
        condition.target.info.device = device;
        condition.target.info.part_of = Some(target);
        condition.read_only()
    }
}

/// A virtual signal just made. Say who writes it to get its handle.
#[must_use = "finish with `read_only()` or `client_writable()` to get the signal's handle"]
pub struct NewVirtual<'a, T: SignalValue = bool> {
    target: &'a mut Target,
    handle: Output<T>,
}

impl<T: SignalValue> NewVirtual<'_, T> {
    /// Only functions set it: a client's write is refused. A number (`f64`) is a measurement
    /// then ([`TargetInfo::measured`]), and of a whole one (`i32`) every change is an event.
    pub fn read_only(self) -> Output<T> {
        let info = &mut self.target.info;
        info.measured = info.kind == TargetKind::Number && !T::IS_WHOLE;
        self.handle
    }

    /// A client writes it too. Such a write is a command like any other: it passes every
    /// `on_command` function.
    pub fn client_writable(self) -> Output<T> {
        self.target.info.writable = true;
        self.handle
    }
}
