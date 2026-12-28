//! Built without the feature `simulated-ring`: a family needs nothing beyond its drivers to be
//! named in a machine file.

/// What a device family brings beside its drivers.
pub trait Simulated {}

impl<F> Simulated for F {}
