//! Virtual signals: signals no terminal backs, which function blocks and clients talk to each
//! other through. To the cycle one is a target whose reading is the whole of it.

use super::io::{Binding, Output, Owner, SignalValue};
use crate::start::config::Config;
use ethercat_port::{Origin, TargetId, TargetInfo, TargetKind};
use std::marker::PhantomData;

impl Config {
    /// Makes a signal no terminal backs, starting at `initial`: a level (`bool`), a whole
    /// number (`i32`) or a value with decimals (`f64`). Every function reads and sets it, and a
    /// client reads it.
    pub fn virtual_signal<T: SignalValue>(
        &mut self,
        name: &str,
        initial: T,
    ) -> NewVirtual<'_, T> {
        let id = self.targets.len();
        let first = initial.value();
        self.targets.push(TargetInfo {
            name: name.to_owned(),
            kind: TargetKind::of(&first),
            writable: false,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
            part_of: None,
        });
        self.initial.push(first);
        self.bindings.push(Binding {
            owner: Owner::Reading,
            local: 0,
        });
        NewVirtual {
            info: &mut self.targets[id],
            handle: Output(id as TargetId, PhantomData),
        }
    }

    /// Makes a condition of one of the machine's targets that a function block reports:
    /// something going on about the target, as its own driver reports a fault. A read-only
    /// level named `<target>.<code>`, on while it lasts, described as a part of the target and
    /// with the target's device, so that whoever shows the target's conditions shows this one.
    pub fn condition_of(&mut self, target: TargetId, code: &str) -> Output {
        let of = &self.targets[usize::from(target)];
        let (name, device) = (format!("{}.{code}", of.name), of.device);
        let condition = self.virtual_signal(&name, false);
        condition.info.device = device;
        condition.info.part_of = Some(target);
        condition.read_only()
    }
}

/// A virtual signal just made. Say who writes it to get its handle.
#[must_use = "finish with `read_only()` or `client_writable()` to get the signal's handle"]
pub struct NewVirtual<'a, T: SignalValue = bool> {
    info: &'a mut TargetInfo,
    handle: Output<T>,
}

impl<T: SignalValue> NewVirtual<'_, T> {
    /// Only functions set it: a client's write is refused.
    pub fn read_only(self) -> Output<T> {
        self.handle
    }

    /// A client writes it too. Such a write is a command like any other: it passes every
    /// `on_command` function.
    pub fn client_writable(self) -> Output<T> {
        self.info.writable = true;
        self.handle
    }
}
