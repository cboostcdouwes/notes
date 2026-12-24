//! Writes the PolyMX machine file in the split's format to standard output, from the 0.0.5
//! server's `machine.toml`, `axis.toml` and `light-lift.toml` in the directory given. What of
//! those files the split has no place for is listed on standard error.

use polymx_machine::{PERIOD_US, translate};
use std::error::Error;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let (Some(directory), None) = (arguments.next(), arguments.next()) else {
        return Err("usage: polymx-translate <the 0.0.5 server's config directory>".into());
    };
    let directory = PathBuf::from(directory);
    let read = |name: &str| {
        let path = directory.join(name);
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let translated = translate(&read("machine.toml")?, &read("axis.toml")?, &read("light-lift.toml")?, PERIOD_US)?;
    for key in &translated.dropped {
        eprintln!("not carried over: {key}");
    }
    print!("{}", translated.machine);
    Ok(())
}
