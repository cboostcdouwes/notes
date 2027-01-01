# ethercat-stock-server

Runs any machine whose machine file says all there is to say of it, without code: every device model there is a driver
for, and the function block types every machine has. [`example.toml`](example.toml) is a small one to start from,
[`complete-example.toml`](complete-example.toml) has one of everything.

    ethercat-stock-server example.toml --check              # what is wrong with the file, without a ring
    ethercat-stock-server example.toml --sim                # on simulated devices; needs the feature simulated-ring
    ethercat-stock-server example.toml --interface enp1s0   # on the real ring

Every key a file may hold, with its choices and defaults, for the models and function block types of this server:

    cargo run -p ethercat-stock-server --bin machine-file-reference > machine-file.md

The debug panel shows the machine on its own drawing when it is given one, an SVG file whose elements name the machine's
signals. The format is in [its README](../ethercat-debug-panel/README.md#the-schematic), and
[`complete-example.svg`](complete-example.svg) is the drawing of `complete-example.toml`:

    ethercat-stock-server complete-example.toml --sim --address 127.0.0.1:50051
    ethercat-debug-panel --server 127.0.0.1:50051 --schematic complete-example.svg

It is also the template for a machine that needs code of its own: a device model, a function block, an abstraction or a
gRPC service. Copy this crate, name it after the machine, keep only the device families it has, and add those steps to
`main`. [`examples/stamp_as_one_target.rs`](examples/stamp_as_one_target.rs) is such a `main` with a small abstraction to
copy from. `polymx-machine` is such a crate, with its deployment in `deploy/`.
