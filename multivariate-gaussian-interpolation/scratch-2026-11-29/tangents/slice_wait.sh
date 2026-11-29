#!/bin/bash
# slice_wait.sh LOG CMD...: wait until the offline slice holds under 8 GB (room for one 6 GB job under its 14 GB cap), run CMD in it (6 GB cap), retry up to twice
# on an out-of-memory kill (exit 137); appends "exit N" to LOG.
log=$1; shift
for attempt in 1 2 3; do
  while :; do
    used=$(systemctl --user show gcrl-offline.slice -p MemoryCurrent --value 2>/dev/null)
    [ -z "$used" ] || [ "$used" = "[not set]" ] && break
    [ "$used" -lt 8589934592 ] && break
    sleep 20
  done
  XLA_PYTHON_CLIENT_PREALLOCATE=false JAX_PLATFORMS=cpu systemd-run --user --scope --slice=gcrl-offline.slice -q \
    -p MemoryMax=6G -p MemorySwapMax=0 "$@"
  code=$?
  echo "attempt $attempt exit $code" >> "$log"
  [ $code -ne 137 ] && break
done
