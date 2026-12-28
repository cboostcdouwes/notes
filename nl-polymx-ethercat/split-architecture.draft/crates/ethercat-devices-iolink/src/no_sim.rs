//! Built without the feature `simulated-ring`: a sensor model needs nothing beyond itself.

use crate::IoLinkSensor;

/// A sensor model a master's driver can be given.
pub trait Fittable: IoLinkSensor {}

impl<S: IoLinkSensor> Fittable for S {}
