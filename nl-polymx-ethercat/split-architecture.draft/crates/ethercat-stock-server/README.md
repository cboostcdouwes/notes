# ethercat-stock-server

Runs any machine whose machine file says all there is to say of it, without code: every device model there is a driver
for, the function block types every machine has, and several axes as one. [`example.toml`](example.toml) is
a small one to start from, [`complete-example.toml`](complete-example.toml) has one of everything.

    ethercat-stock-server example.toml --check              # what is wrong with the file, without a ring
    ethercat-stock-server example.toml --sim                # on simulated devices; needs the feature simulated-ring
    ethercat-stock-server example.toml --interface enp1s0   # on the real ring

It is also the template for a machine that needs code of its own: a device model, a function block, an abstraction or a
gRPC service. Copy this crate, name it after the machine, keep only the device families it has, and add those steps to
`main`. `polymx-machine` is such a crate, with its deployment in `deploy/`.
