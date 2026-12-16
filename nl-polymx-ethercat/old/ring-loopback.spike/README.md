# Spike: ring loopback

One digital output of the real ring wired back to one digital input. Measures, per period, how late
the cycle wakes and how long one exchange takes, and per edge after how many periods a written level
is read back. Throwaway; not part of any design.

Only the two looped terminals go to OP. Every other device stays in PRE-OP: no process data, outputs
off. The program refuses to go to OP unless the output's ring index holds an `EL2*` and the input's
an `EL1*`.

## Before a run

- The safety controller is tripped and stays tripped (it gets no process data from this program).
- No other EtherCAT master is on the interface: the server's container is stopped, through Compose,
  so that its restart policy does not bring it back.

## Build

    cargo build --release --target x86_64-unknown-linux-musl

A static binary; it needs nothing on the machine it runs on.

## Run

Needs raw-socket access to the interface (root, or `setcap cap_net_raw+ep`), and for `--priority`
also `cap_sys_nice` and `cap_ipc_lock`. The interface is the one the server's `docker-compose.yml`
names. Ring indexes and channels count from 0, as in the machine file.

    ring-loopback <interface> --out <index>:<channel> --in <index>:<channel> \
        --period-us <n> --edges <n> [--hold <periods>] [--timeout <periods>] [--priority <n>]

Ctrl-C ends a run early; the summary is still printed and the output is set low first.

## Reading the result

- *wake-up after the deadline*: how late the cycle thread woke, per period.
- *exchange, send to receive*: one frame through the whole ring and back.
- *read back after N periods*: exchanges after the one that carried the write, up to the one that
  read the new level.
- *latency at least / at most*: the bracket for the signal's own delay (output stage, wire, input
  filter). An exchange latches outputs and samples inputs somewhere between its send and its
  receive, so the delay lies between "last exchange that read the old level was sent, minus the
  writing exchange received" and "first exchange that read the new level was received, minus the
  writing exchange sent". A shorter period narrows the bracket.

An edge is discarded when an exchange failed between the write and its echo, or when the input was
not at the old level when the write went out.
