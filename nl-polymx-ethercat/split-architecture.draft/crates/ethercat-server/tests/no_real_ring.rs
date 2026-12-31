//! `--interface` in a server built without the feature `ethercrab`.
#![cfg(not(feature = "ethercrab"))]

mod common;

use common::{families, machine};
use ethercat_server::{Arguments, ExtraServices, Parser, RunError, SimulatedRing, run};

#[test]
fn a_server_built_without_the_real_ring_says_so_also_where_the_address_is_taken() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let on_a_ring = ["server", "machine.toml", "--interface", "eth0", "--address", &address];
    let arguments = Arguments::try_parse_from(on_a_ring).unwrap();
    let (file, families) = (machine(), families());
    let config = file.config(&families);
    let result =
        run(config, &file, &arguments, Vec::new(), |_| ExtraServices::default(), SimulatedRing::of_the_file(&families));
    assert!(matches!(result, Err(RunError::NoRealRing)), "{result:?}");
}
