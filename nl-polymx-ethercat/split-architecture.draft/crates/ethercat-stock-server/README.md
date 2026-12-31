# ethercat-stock-server

Runs any machine whose machine file says all there is to say of it, without code: every device model there is a driver
for, and the function block types every machine has. [`example.toml`](example.toml) is such a file.

    ethercat-stock-server example.toml --check              # what is wrong with the file, without a ring
    ethercat-stock-server example.toml --sim                # on simulated devices; needs the feature simulated-ring
    ethercat-stock-server example.toml --interface enp1s0   # on the real ring

A machine needs a crate of its own, with this `main` as its start, once it has a device model, a function block, an
abstraction or a gRPC service of its own. `polymx-machine` is one.
