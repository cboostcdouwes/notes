//! What a machine writes function blocks with beyond the configuration's own `on_cycle` and
//! `on_command`, written against what this crate exports and no part of the cycle or the start.
//!
//! - `sequence`: a cycle function written as one `async` function.
//! - `utility`: ready-made function blocks every machine can use.

pub(crate) mod sequence;
pub mod utility;
