# gRPC latency between two Docker containers on one PC

Measured 2026-12-23 on an Intel Core i7-10750H laptop CPU, Linux 7.3.4, frequency governor `powersave`. The PC was not idle: load average 0.65 to 1.45 around the runs, with two unrelated containers running.

## Result

Times in microseconds. Each cell is the lowest and highest value over three complete runs; the separate runs are in `runs.txt`.

| Case | Unary median | p99 | p99.9 | max | Calls/s | Stream median | p99 | p99.9 | max |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| 1. Rust, TCP over bridge | 95–98 | 153–161 | 282–293 | 647–742 | 9791–10092 | 125–170 | 415–426 | 571–585 | 775–1324 |
| 2. Rust, Unix socket | 74–75 | 114–124 | 224–244 | 369–2062 | 12626–12922 | 61–90 | 419–492 | 571–2862 | 2295–5801 |
| 3. Python, TCP over bridge | 135–141 | 202–237 | 343–387 | 437–3401 | 6685–7088 | 117–155 | 428–465 | 603–2439 | 998–6597 |
| 4. Python, Unix socket | 116–123 | 170–267 | 319–652 | 443–4960 | 7530–8283 | 97–133 | 420–477 | 555–2278 | 5303–8186 |
| 5. Rust, loopback TCP, same container | 81–95 | 143–162 | 227–335 | 318–6411 | 10002–11655 | 80–125 | 391–421 | 521–572 | 681–2223 |

For scale: a control loop period is 10 000 µs on this machine and 1 000 µs on others. A 100 µs round trip is 0.01 and 0.1 of those.

- **Unary**: round trip of a 64-byte echo, 20 000 calls one after another on one connection, after 1 000 warm-up calls. Calls/s is for that one caller, with one call outstanding at a time.
- **Stream**: delay from the server creating a message to the client program receiving it, 20 000 messages at 1 000 per second. Both sides read `CLOCK_MONOTONIC`, which containers on one PC share.

## Cases

The server is the same Rust (tonic 0.12) process in every case.

1. Rust client in a second container, TCP over a user-defined Docker bridge network.
2. Rust client in a second container, Unix domain socket on a volume both containers mount.
3. Python client (grpcio 1.83, synchronous API) in a second container, TCP over the bridge.
4. The same Python client over the Unix domain socket.
5. Rust client inside the server's container, loopback TCP. Meant as the floor, but case 2 has the lower unary median.

`TCP_NODELAY` is set explicitly in the Rust server and client. The Python client relies on the gRPC C core setting it; this was not checked separately.

## Python over a Unix socket needs an option

With default options, every Python call over the Unix socket failed with `RST_STREAM` error code 1. Setting the channel option `grpc.default_authority` to `localhost` fixed it (see `client.py`). The probable cause is that the C core sends the percent-encoded socket path as `:authority`, which the Rust HTTP/2 library rejects; the traffic itself was not inspected.

## Run it again

`./run.sh` builds, runs all cases once in about two minutes and prints the table. It needs Docker, the Rust target `x86_64-unknown-linux-musl`, `protoc`, the crates in the local cargo registry and the two local images named in the script. Set `CARGO_TARGET_DIR` to build somewhere other than the script's default.

## What the numbers do not show

- Any other PC, including the machine's own computer.
- Behaviour with a realtime kernel, realtime priorities or pinned CPUs, or next to a running control loop. None were used.
- Heavy CPU load, several clients at once, or messages larger than 64 bytes.
- A unary call made after a pause. The calls here follow each other directly, so the CPU has little time to go to sleep between them.
- A browser debug panel's path (gRPC-Web or a proxy).
- Shared memory, which was not measured.
- glibc's memory allocator: the Rust binary is linked statically with musl.

## Not measured: a client on another computer

Asked by the user on 2026-12-23: a client that reaches the server over Ethernet through a switch, also with the
network congested. Both containers here ran on one PC, so these numbers say nothing about it. It needs two
computers and a switch; `run.sh` can be split for that (the server's part on one, a client's on the other).
