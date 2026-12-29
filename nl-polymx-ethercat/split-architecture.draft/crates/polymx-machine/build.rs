use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=interface-0.0.5/API_VERSION");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    tonic_build::configure()
        .file_descriptor_set_path(out.join("interface_0_0_5_descriptor.bin"))
        .compile_protos(&["interface-0.0.5/bus.proto"], &["interface-0.0.5"])
}
