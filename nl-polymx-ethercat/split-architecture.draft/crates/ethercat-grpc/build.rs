fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=proto/INTERFACE_VERSION");
    tonic_build::compile_protos("proto/machine.proto")
}
