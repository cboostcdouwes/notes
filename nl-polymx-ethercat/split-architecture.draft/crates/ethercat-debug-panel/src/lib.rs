//! A debug panel for any machine on the generic server. The program is a plain client of the
//! gRPC interface: it needs nothing in a machine's `main`, and knows no machine. Everything a
//! page shows comes from the machine's description.
//!
//! - `machine`: the calls to the machine's server.
//! - `json`: the interface's messages as the JSON the page gets, and the page's commands as
//!   messages.
//! - `words`: an outcome, a rejection or a failed call in words.
//! - `pages`: what an open page has of its own: how often it takes a reading, and the levels it
//!   has the program toggle in place of a client the machine expects.
//! - `schematic`: the machine's own drawing, which the page lays its readings over.
//! - `routes`: what the program serves: the page's files and its JSON interface.

#![forbid(unsafe_code)]

mod json;
mod machine;
mod pages;
mod routes;
mod schematic;
mod words;

pub use json::view;
pub use machine::Machine;
pub use routes::{PanelOptions, panel};
pub use schematic::{NotServed, Refused, Schematic};
