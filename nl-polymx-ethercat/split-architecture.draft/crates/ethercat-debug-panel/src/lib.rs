//! A debug panel for any machine on the generic server: a web page, and the machine's gRPC
//! interface as JSON for it. The program is a plain client of that interface: it needs nothing in
//! a machine's `main`, and knows no machine and none of the messages it passes on. What the page
//! shows, the page makes of the machine's description itself.
//!
//! - `machine`: the calls of the machine's server, their messages as JSON.
//! - `pages`: the pages that are open, and the levels the program toggles for each in place of a
//!   client the machine expects.
//! - `schematic`: the machine's own drawing, which the page lays its readings over.
//! - `routes`: what the program serves: the page's files, the calls, and what is the panel's own.

#![forbid(unsafe_code)]

mod machine;
mod pages;
mod routes;
mod schematic;

pub use machine::Machine;
pub use routes::{PanelOptions, panel};
pub use schematic::{NotServed, Refused, Schematic};
