//! Virtual signals: signals no terminal backs, which function blocks and clients talk to each
//! other through. To the cycle one is a target whose reading is the whole of it.

use super::io::{Binding, Io, Limited, Owner, Read, Set, digital, handle_id, number, sealed};
use crate::start::config::Config;
use ethercat_port::{Origin, Reason, TargetId, TargetInfo, TargetKind, Value};

impl Config {
    /// Makes a signal no terminal backs, starting at `initial`: a level (`bool`) or a number
    /// (`i32`). Every function reads and sets it; a client reads it, and watches a level.
    pub fn virtual_signal<T: VirtualValue>(
        &mut self,
        name: &str,
        initial: T,
    ) -> NewVirtual<'_, T::Handle> {
        let id = self.targets.len();
        let (read_only, client_writable) = T::kinds();
        self.targets.push(TargetInfo {
            name: name.to_owned(),
            kind: read_only,
            origin: Origin::Virtual,
            device: None,
            features: Vec::new(),
            limits: Vec::new(),
            unit: None,
            fault_codes: &[],
            part_of: None,
        });
        self.initial.push(initial.value());
        self.bindings.push(Binding {
            owner: Owner::Reading,
            local: 0,
        });
        NewVirtual {
            info: &mut self.targets[id],
            client_writable,
            handle: T::handle(id as TargetId),
        }
    }

    /// Makes a condition of one of the machine's targets that a function block reports:
    /// something going on about the target, as its own driver reports a fault. A read-only
    /// level named `<target>.<code>`, on while it lasts, described as a part of the target and
    /// with the target's device, so that whoever shows the target's conditions shows this one.
    pub fn condition_of(&mut self, target: TargetId, code: &str) -> Virtual {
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
pub struct NewVirtual<'a, H = Virtual> {
    info: &'a mut TargetInfo,
    /// The signal's kind once a client writes it.
    client_writable: TargetKind,
    handle: H,
}

impl<H> NewVirtual<'_, H> {
    /// Only functions set it. A client's write is refused, and to a client it shows as an input.
    pub fn read_only(self) -> H {
        self.handle
    }

    /// A client writes it too. Such a write is a command like any other: it passes every
    /// `on_command` function. To a client the signal shows as an output.
    pub fn client_writable(self) -> H {
        self.info.kind = self.client_writable;
        self.handle
    }
}

/// A virtual signal the configuration made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Virtual(pub(crate) TargetId);
/// A virtual signal that holds a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualNumber(pub(crate) TargetId);

mod only_these {
    pub trait Value {}
    impl Value for bool {}
    impl Value for i32 {}
}

/// A value a virtual signal can hold: a level (`bool`) or a number (`i32`).
pub trait VirtualValue: only_these::Value {
    /// The signal's handle.
    type Handle;
    #[doc(hidden)]
    fn value(self) -> Value;
    /// The signal's kind while only functions set it, and once a client writes it too.
    #[doc(hidden)]
    fn kinds() -> (TargetKind, TargetKind);
    #[doc(hidden)]
    fn handle(target: TargetId) -> Self::Handle;
}

impl VirtualValue for bool {
    type Handle = Virtual;
    fn value(self) -> Value {
        Value::Digital(self)
    }
    fn kinds() -> (TargetKind, TargetKind) {
        (TargetKind::DigitalIn, TargetKind::DigitalOut)
    }
    fn handle(target: TargetId) -> Virtual {
        Virtual(target)
    }
}

impl VirtualValue for i32 {
    type Handle = VirtualNumber;
    fn value(self) -> Value {
        Value::Number(self)
    }
    fn kinds() -> (TargetKind, TargetKind) {
        (TargetKind::NumberIn, TargetKind::NumberOut)
    }
    fn handle(target: TargetId) -> VirtualNumber {
        VirtualNumber(target)
    }
}

handle_id!(Virtual, VirtualNumber);

impl sealed::Handle for Virtual {}
impl sealed::Handle for VirtualNumber {}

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

impl Read for VirtualNumber {
    type Reading = i32;
    fn read(self, io: &Io) -> i32 {
        number(io.value(self.0).0)
    }
}

impl Set for VirtualNumber {
    type Value = i32;
    /// The cycle refuses a number outside the limits the machine states for the signal. One
    /// without limits takes every number.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, number: i32) -> Result<(), Reason> {
        io.write(self.0, Value::Number(number))
    }
}

impl Limited for VirtualNumber {
    fn target(self) -> TargetId {
        self.0
    }
}
