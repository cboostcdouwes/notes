# capability-launcher (draft)

A development tool for a PC with an EtherCAT bench: `ethercat-launch <program> [argument]...` starts
the program with the capabilities an EtherCAT master needs, so a freshly built server or test binary
runs on the real bus without `sudo` and without `setcap` on every build. Not for production: there
the container gets its permissions from Compose.

Draft: tried on a development PC first; whether it goes into the repository is undecided.

## How it works

The launcher's own file carries the capabilities, installed once. At each start it makes them
ambient and executes the program, which then holds them whatever file it is, also a file on a
`nosuid` mount such as `/tmp`. The capabilities and what each is for: `CAPABILITIES` in
`src/lib.rs`.

Whoever may execute the launcher can start **any** program with these capabilities. Install it
executable for one group only.

## Build

    cargo build --offline --release --target x86_64-unknown-linux-musl

The static build on purpose. A launcher linked against glibc removes `LD_LIBRARY_PATH` and the
other loader variables from the program's environment (glibc does that in every program whose file
has capabilities); `cargo run` and `cargo test` set `LD_LIBRARY_PATH`.

## Install, once per PC

    sudo install -o root -g <group> -m 0750 <target>/x86_64-unknown-linux-musl/release/ethercat-launch /usr/local/bin/
    ethercat-launch true

The second command fails and prints the `setcap` command to run as root. The directory must not be
mounted `nosuid`. Installing a new build removes the capabilities again.

Check, as the developer:

    ethercat-launch grep Cap /proc/self/status

`CapEff` and `CapAmb` are no longer zero.

## Use

    ethercat-launch <program> [argument]...

or for everything Cargo starts in one shell:

    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER=ethercat-launch

Exit codes: the program's own; the launcher's are the `EXIT_*` constants in `src/lib.rs`.

## Tests

    cargo test --offline

They run the launcher through `unshare --user` (util-linux), which needs unprivileged user
namespaces. Inside such a namespace the launcher has every capability or none, so the tests cover
what it does with them, not the file capabilities.

The file capabilities were checked by hand on 2026-12-17 in a container (root installs the launcher
as above, user `nobody` uses it): the launched program had the three capabilities permitted,
effective and ambient, also when its file was on a `nosuid` mount; it could open a raw packet
socket, set `SCHED_FIFO` 80 and `mlockall` past its limit, all three refused without the launcher;
a user outside the group could not execute the launcher.

Installed on a development PC the same day: the check above shows the three capabilities, and the
draft's `blinker` demonstration ran through the launcher on the bench's coupler with
`--priority 80`; without the launcher its raw socket is refused.
