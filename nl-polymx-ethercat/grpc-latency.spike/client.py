"""`client.py <label> <host:port | unix:/path>`: src/main.rs's client, in Python."""

import struct
import sys
import time

import grpc

WARM_UP = 1_000
CALLS = 20_000
PAYLOAD_BYTES = 64
TICKS = 20_000
TICKS_PER_SECOND = 1_000


def varint(value: int) -> bytes:
    out = bytearray()
    while value > 0x7F:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def cells(ns: list[int]) -> str:
    """Median, p99, p99.9 (nearest rank) and maximum, in microseconds, as table cells."""
    ns = sorted(ns)
    ranks = (-(-len(ns) * per_mille // 1000) - 1 for per_mille in (500, 990, 999, 1000))
    return " | ".join(f"{ns[rank] / 1000:.0f}" for rank in ranks)


label, target = sys.argv[1:]
# The messages of latency.proto in protobuf wire format; no generated stubs needed.
payload = b"\x0a" + varint(PAYLOAD_BYTES) + b"\x5a" * PAYLOAD_BYTES
tick_request = b"\x08" + varint(TICKS_PER_SECOND) + b"\x10" + varint(TICKS)
tick = struct.Struct("<xQ")

# gRPC's C core, which this uses, sets TCP_NODELAY on its TCP sockets itself.
# Without this option every call to a unix: target fails with RST_STREAM error code 1, probably
# because the Rust server rejects the percent-encoded socket path the core sends as :authority.
with grpc.insecure_channel(target, options=[("grpc.default_authority", "localhost")]) as channel:
    grpc.channel_ready_future(channel).result(timeout=10)
    ping = channel.unary_unary("/latency.Latency/Ping")
    ticks = channel.unary_stream("/latency.Latency/Ticks")

    for _ in range(WARM_UP):
        ping(payload)
    round_trips = []
    start = time.monotonic_ns()
    for _ in range(CALLS):
        sent = time.monotonic_ns()
        reply = ping(payload)
        round_trips.append(time.monotonic_ns() - sent)
        assert reply == payload
    calls_per_second = CALLS / ((time.monotonic_ns() - start) / 1e9)

    delays = []
    for message in ticks(tick_request):
        received = time.monotonic_ns()
        delays.append(received - tick.unpack(message)[0])
    assert len(delays) == TICKS

print(f"| {label} | {cells(round_trips)} | {calls_per_second:.0f} | {cells(delays)} |")
