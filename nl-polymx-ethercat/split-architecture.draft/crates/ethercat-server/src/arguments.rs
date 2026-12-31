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

    /// Record what the server asks of the ring and what the ring answers, in a new file in this
    /// directory.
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

    fn given(arguments: &[&str]) -> Result<Arguments, clap::Error> {
        Arguments::try_parse_from(["server", "machine.toml"].iter().chain(arguments))
    }

    #[test]
    fn a_server_runs_on_an_interface_or_on_the_simulated_ring_and_never_on_both() {
        assert_eq!(given(&["--interface", "eth0"]).unwrap().interface.as_deref(), Some("eth0"));
        assert!(given(&["--sim"]).unwrap().sim);
        assert!(given(&["--sim", "--interface", "eth0"]).is_err());
    }

    #[test]
    fn without_a_ring_only_a_check_is_taken() {
        assert!(given(&[]).is_err());
        assert!(given(&["--check"]).unwrap().check);
    }

    #[cfg(feature = "describe")]
    #[test]
    fn a_description_is_asked_for_without_a_ring_and_not_together_with_a_check() {
        assert!(given(&["--describe"]).unwrap().describe);
        assert!(given(&["--describe", "--check"]).is_err());
    }

    #[test]
    fn a_priority_outside_what_the_scheduler_has_is_refused() {
        assert_eq!(given(&["--sim", "--priority", "80"]).unwrap().priority, Some(80));
        for outside in ["0", "100"] {
            assert!(given(&["--sim", "--priority", outside]).is_err(), "{outside}");
        }
    }

    #[test]
    fn an_address_that_is_none_is_refused() {
        assert!(given(&["--sim", "--address", "nowhere"]).is_err());
    }

    #[test]
    fn the_machine_file_has_to_be_named() {
        assert!(Arguments::try_parse_from(["server", "--sim"]).is_err());
    }
}
