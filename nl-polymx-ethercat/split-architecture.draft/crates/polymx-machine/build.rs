use std::path::PathBuf;

/// 0.0.5's interface, one file per service.
const INTERFACE_0_0_5: &str = "interface-0.0.5";

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed={INTERFACE_0_0_5}");
    let mut protos = Vec::new();
    for entry in std::fs::read_dir(INTERFACE_0_0_5)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "proto") {
            protos.push(path);
        }
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));
    tonic_build::configure()
        .file_descriptor_set_path(out.join("interface_0_0_5_descriptor.bin"))
        .compile_protos(&protos, &[PathBuf::from(INTERFACE_0_0_5)])
}
