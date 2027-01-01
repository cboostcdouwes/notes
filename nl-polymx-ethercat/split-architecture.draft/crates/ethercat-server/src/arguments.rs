//! What differs per computer a machine's server runs on.

use clap::Parser;
use std::net::SocketAddr;
use std::path::PathBuf;

/// Every machine's command line. A machine with arguments of its own includes these in its
/// own with `#[command(flatten)]`.
#[derive(Debug, Clone, PartialEq, Eq, Parser)]
pub struct Arguments {
    /// The machine file.
    pub machine: PathBuf,

    /// The network interface the EtherCAT ring is on.
    #[cfg_attr(
        not(feature = "describe"),
        arg(long, value_name = "NAME", conflicts_with = "sim", required_unless_present_any = ["sim", "check"])
    )]
    #[cfg_attr(
        feature = "describe",
        arg(long, value_name = "NAME", conflicts_with = "sim", required_unless_present_any = ["sim", "check", "describe"])
    )]
    pub interface: Option<String>,

    /// Run on the machine's simulated devices in place of a ring.
    #[arg(long)]
    pub sim: bool,

    /// What the gRPC interface listens on.
    #[arg(long, value_name = "IP:PORT", default_value = "127.0.0.1:50051")]
    pub address: SocketAddr,

    /// SCHED_FIFO priority of the cycle thread. With one, all memory is locked.
    #[arg(long, value_parser = clap::value_parser!(i32).range(1..=99))]
    pub priority: Option<i32>,

    /// The core the cycle thread is pinned to.
    #[arg(long)]
    pub core: Option<usize>,

    /// Let clients read and write the objects of the devices' dictionaries and the registers
    /// of their EtherCAT controllers.
    #[arg(long)]
    pub debug_objects: bool,

    /// Record what goes over the ring and what clients read, in a new file in this directory.
    /// `ethercat-playback` plays it.
    #[arg(long, value_name = "DIRECTORY")]
    pub record_in: Option<PathBuf>,

    /// Report everything the start refuses before it touches the ring, then exit.
    #[arg(long)]
    pub check: bool,

    /// Write the machine's description as Markdown to standard output, then exit: its targets
    /// by the group they are shown in, and its function blocks. Touches no ring.
    #[cfg(feature = "describe")]
    #[arg(long, conflicts_with = "check")]
    pub describe: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::a_ring("machine.toml --interface eth0")]
    #[case::the_simulated_ring("machine.toml --sim")]
    #[case::a_check_without_a_ring("machine.toml --check")]
    #[cfg_attr(feature = "describe", case::a_description_without_a_ring("machine.toml --describe"))]
    #[case::the_lowest_priority("machine.toml --sim --priority 1")]
    #[case::the_highest_priority("machine.toml --sim --priority 99")]
    #[case::an_address("machine.toml --sim --address 0.0.0.0:50051")]
    fn a_server_takes(#[case] arguments: &str) {
        if let Err(error) = given(arguments) {
            panic!("{error}");
        }
    }

    #[rstest]
    #[case::no_machine_file("--sim")]
    #[case::neither_a_ring_nor_a_simulated_one("machine.toml")]
    #[case::a_ring_and_a_simulated_one("machine.toml --sim --interface eth0")]
    #[cfg_attr(feature = "describe", case::a_description_and_a_check("machine.toml --describe --check"))]
    #[case::a_priority_below_the_lowest("machine.toml --sim --priority 0")]
    #[case::a_priority_above_the_highest("machine.toml --sim --priority 100")]
    #[case::an_address_that_is_none("machine.toml --sim --address nowhere")]
    fn a_server_refuses(#[case] arguments: &str) {
        assert!(given(arguments).is_err());
    }

    fn given(arguments: &str) -> Result<Arguments, clap::Error> {
        Arguments::try_parse_from(["server"].into_iter().chain(arguments.split(' ')))
    }
}
