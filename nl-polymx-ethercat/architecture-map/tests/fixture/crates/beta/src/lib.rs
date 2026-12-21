//! Part `b`: uses `a` through its interface and around it.

use alpha::api::Api;

pub struct B;

impl Api for B {
    fn run(&self) -> u32 {
        alpha::helper()
    }
}
