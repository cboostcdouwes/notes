//! Writes the reference of the machine file to standard output, for the server beside it.

#[path = "../families.rs"]
mod families;

use ethercat_machine_file::{FunctionBlockTypes, reference};

fn main() {
    print!("{}", reference(&families::families(), &FunctionBlockTypes::every_machines()));
}
