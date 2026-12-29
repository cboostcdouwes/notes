//! Virtual signals: signals no terminal backs, which function blocks and clients talk to each
//! other through. To the cycle one is a target whose reading is the whole of it.

use super::io::{Binding, Io, Limited, Owner, Read, Set, digital, handle_id, number, sealed};
use crate::start::config::Config;
use ethercat_port::{Origin, Reason, TargetId, TargetInfo, TargetKind, Value};

impl Config {
    /// Makes a signal no terminal backs, starting at `initial`: a level (`bool`), a whole
    /// number (`i32`) or a value with decimals (`f64`). Every function reads and sets it; a
    /// client reads it, and watches a level, a whole number and a value with decimals it
    /// writes. A value with decimals that only functions set is a measurement to a client.
    pub fn virtual_signal<T: VirtualValue>(
        &mut self,
        name: &str,
        initial: T,
    ) -> NewVirtual<'_, T> {
        let id = self.targets.len();
        let (read_only, _) = T::kinds();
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
        self.initial.push(initial.value(false));
        self.bindings.push(Binding {
            owner: Owner::Reading,
            local: 0,
        });
        NewVirtual {
            info: &mut self.targets[id],
            first: &mut self.initial[id],
            initial,
            target: id as TargetId,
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
pub struct NewVirtual<'a, T: VirtualValue = bool> {
    info: &'a mut TargetInfo,
    /// The value the signal starts with, as the cycle holds it.
    first: &'a mut Value,
    initial: T,
    target: TargetId,
}

impl<T: VirtualValue> NewVirtual<'_, T> {
    /// Only functions set it. A client's write is refused, and to a client it shows as an input.
    pub fn read_only(self) -> T::Handle {
        T::handle(self.target, false)
    }

    /// A client writes it too. Such a write is a command like any other: it passes every
    /// `on_command` function. To a client the signal shows as an output.
    pub fn client_writable(self) -> T::Handle {
        let (_, client_writable) = T::kinds();
        self.info.kind = client_writable;
        *self.first = self.initial.value(true);
        T::handle(self.target, true)
    }
}

/// A virtual signal the configuration made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Virtual(pub(crate) TargetId);
/// A virtual signal that holds a whole number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualNumber(pub(crate) TargetId);
/// A virtual signal that holds a value with decimals: one a client writes, or a measurement
/// where only functions set it.
// Provisional name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualDecimal(pub(crate) TargetId, WrittenByClients);

/// Whether a client writes the signal too, which decides the value it holds.
type WrittenByClients = bool;

mod only_these {
    pub trait Value {}
    impl Value for bool {}
    impl Value for i32 {}
    impl Value for f64 {}
}

/// A value a virtual signal can hold: a level (`bool`), a whole number (`i32`) or a value with
/// decimals (`f64`).
pub trait VirtualValue: only_these::Value + Copy {
    /// The signal's handle.
    type Handle;
    /// The value as the cycle holds it, for a signal a client writes too or one it does not.
    #[doc(hidden)]
    fn value(self, client_writable: bool) -> Value;
    /// The signal's kind while only functions set it, and once a client writes it too.
    #[doc(hidden)]
    fn kinds() -> (TargetKind, TargetKind);
    #[doc(hidden)]
    fn handle(target: TargetId, client_writable: bool) -> Self::Handle;
}

impl VirtualValue for bool {
    type Handle = Virtual;
    fn value(self, _: bool) -> Value {
        Value::Digital(self)
    }
    fn kinds() -> (TargetKind, TargetKind) {
        (TargetKind::DigitalIn, TargetKind::DigitalOut)
    }
    fn handle(target: TargetId, _: bool) -> Virtual {
        Virtual(target)
    }
}

impl VirtualValue for i32 {
    type Handle = VirtualNumber;
    fn value(self, _: bool) -> Value {
        Value::Number(self)
    }
    fn kinds() -> (TargetKind, TargetKind) {
        (TargetKind::NumberIn, TargetKind::NumberOut)
    }
    fn handle(target: TargetId, _: bool) -> VirtualNumber {
        VirtualNumber(target)
    }
}

impl VirtualValue for f64 {
    type Handle = VirtualDecimal;
    fn value(self, client_writable: bool) -> Value {
        decimal_value(self, client_writable)
    }
    fn kinds() -> (TargetKind, TargetKind) {
        (TargetKind::Measurement, TargetKind::DecimalOut)
    }
    fn handle(target: TargetId, client_writable: bool) -> VirtualDecimal {
        VirtualDecimal(target, client_writable)
    }
}

/// A value with decimals as its virtual signal holds it: what a client writes where one does,
/// a measurement that is always there where only functions set it.
fn decimal_value(value: f64, client_writable: bool) -> Value {
    match client_writable {
        true => Value::Decimal(value),
        false => Value::Measurement(Some(value)),
    }
}

handle_id!(Virtual, VirtualNumber, VirtualDecimal);

impl sealed::Handle for Virtual {}
impl sealed::Handle for VirtualNumber {}
impl sealed::Handle for VirtualDecimal {}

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

impl Read for VirtualDecimal {
    type Reading = f64;
    fn read(self, io: &Io) -> f64 {
        match io.value(self.0).0 {
            Value::Decimal(value) | Value::Measurement(Some(value)) => value,
            _ => unreachable!("a virtual value with decimals holds one from the start"),
        }
    }
}

impl Set for VirtualDecimal {
    type Value = f64;
    /// The cycle refuses a value that is no finite number, and one outside the limits the
    /// machine states for a signal a client writes too.
    type Done = Result<(), Reason>;
    fn set(self, io: &Io, value: f64) -> Result<(), Reason> {
        io.write(self.0, decimal_value(value, self.1))
    }
}

impl Limited for VirtualDecimal {
    fn target(self) -> TargetId {
        self.0
    }
}
