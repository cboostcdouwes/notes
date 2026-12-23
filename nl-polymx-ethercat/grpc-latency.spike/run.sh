#!/usr/bin/env bash
# Builds the binary, runs the five cases and prints the result table. Needs no network.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"

: "${CARGO_TARGET_DIR:=/tmp/claude-1000/s/312215487008/scratchpad/grpc-latency-target}"
export CARGO_TARGET_DIR CARGO_BUILD_BUILD_DIR="$CARGO_TARGET_DIR" CARGO_BUILD_RUSTC_WRAPPER=""
target=x86_64-unknown-linux-musl # static: runs in any image, whatever its libc
cargo build --offline --release --target "$target"
binary=$CARGO_TARGET_DIR/$target/release/grpc-latency

rust_image=cboost-c-nas:5100/polymx-ethercat-server:0.1.0-rc3
python_image=cboost-c-nas:5100/polymx-qc:0.1.0-rc3
prefix=grpc-latency-spike
server=$prefix-server client=$prefix-client network=$prefix-net volume=$prefix-socket
port=50051

cleanup() {
    docker rm -f "$server" "$client" >/dev/null 2>&1 || true
    docker network rm "$network" >/dev/null 2>&1 || true
    docker volume rm "$volume" >/dev/null 2>&1 || true
}
trap cleanup EXIT
trap 'exit 130' INT TERM
cleanup

docker network create "$network" >/dev/null
docker volume create "$volume" >/dev/null
common=(--rm --pull never --network "$network" -v "$volume:/socket")
docker run -d "${common[@]}" --name "$server" -v "$binary:/grpc-latency:ro" \
    --entrypoint /grpc-latency "$rust_image" server "0.0.0.0:$port" /socket/grpc.sock >/dev/null
for _ in {1..50}; do
    docker exec "$server" test -S /socket/grpc.sock && break
    sleep 0.1
done

rust_client() {
    docker run "${common[@]}" --name "$client" -v "$binary:/grpc-latency:ro" \
        --entrypoint /grpc-latency "$rust_image" client "$@"
}
python_client() {
    docker run "${common[@]}" --name "$client" -v "$PWD/client.py:/client.py:ro" \
        --entrypoint python3 "$python_image" /client.py "$@"
}

echo "CPU: $(lscpu | sed -n 's/^Model name: *//p'), governor $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor)"
echo "Before: $(uptime)"
echo
echo "| Case | Unary median | p99 | p99.9 | max | Calls/s | Stream median | p99 | p99.9 | max |"
echo "|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|"
rust_client "1. Rust, TCP over bridge" "http://$server:$port"
rust_client "2. Rust, Unix socket" unix:/socket/grpc.sock
python_client "3. Python, TCP over bridge" "$server:$port"
python_client "4. Python, Unix socket" unix:/socket/grpc.sock
docker exec "$server" /grpc-latency client "5. Rust, loopback TCP, same container" "http://127.0.0.1:$port"
echo
echo "After: $(uptime)"
