#!/bin/bash
# Run an offline JAX job in the shared capped slice, at most two at once across all partners (each up to 6 GB in a
# 14 GB slice). Waits for a free slot: usage  offline.sh COMMAND [ARGS...]
locks=/tmp/gcrl-offline-locks; mkdir -p "$locks"
while true; do
  for slot in 1 2; do
    exec {fd}>"$locks/slot-$slot"
    if flock -n "$fd"; then
      systemd-run --user --scope -q --slice=gcrl-offline.slice -p MemoryMax=6G -p MemorySwapMax=0 "$@"
      code=$?; flock -u "$fd"; exit $code
    fi
    exec {fd}>&-
  done
  sleep 10
done
