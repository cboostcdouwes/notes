use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=proto/INTERFACE_VERSION");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    // The descriptor set is what the reflection service of `serve` answers from.
    tonic_build::configure()
        .file_descriptor_set_path(out.join("machine_descriptor.bin"))
        .compile_protos(&["proto/machine.proto"], &["proto"])
}
