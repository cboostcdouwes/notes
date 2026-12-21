//! Part `a`: its interface is `alpha::api`.

pub mod api {
    use crate::Inner;

    /// Runs a step.
    pub trait Api {
        fn run(&self) -> u32;
    }

    pub struct Settings {
        pub speed: u32,
        pub extra: bool,
    }

    pub enum Mode {
        Fast,
        Slow,
    }

    pub fn make(level: u32) -> Inner {
        let _ = level;
        Inner
    }
}

/// In no interface, named by `api::make`.
pub struct Inner;

/// In no interface, used by part `b`.
pub fn helper() -> u32 {
    1
}

/// In no interface and used by no other part.
pub fn unused() {}

/// Selected by two interfaces.
pub struct Twice;

/// Listed by an interface of part `b`.
pub fn foreign_one() {}
