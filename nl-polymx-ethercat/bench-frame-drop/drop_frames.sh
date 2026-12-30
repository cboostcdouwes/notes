#!/bin/bash
# Drops every frame this PC sends on an EtherCAT interface, for exact short times, with the link up.
# For the bench only. Run as root:   drop_frames.sh <interface> [milliseconds]...
# Each time is done REPEATS times, PAUSE seconds apart. The rule is removed after each, and at any end of the script.
set -euo pipefail
REPEATS=${REPEATS:-5} PAUSE=${PAUSE:-3}

(( $# )) || { echo "usage: $0 <interface> [milliseconds]..." >&2; exit 2; }
interface=$1; shift
(( $# )) || set -- 20 50 60 70 75 85 100 300
for ms; do [[ $ms =~ ^[1-9][0-9]{0,3}$ ]] || { echo "not a time of 1 to 9999 ms: $ms" >&2; exit 2; }; done
ip link show dev "$interface" >/dev/null || exit 1
# An interface with an address of its own beside the automatic link-local one is a network, not a ring.
if [[ -n $(ip -o address show dev "$interface" scope global) ]]; then
    echo "$interface has a network address: not dropping its frames" >&2; exit 1
fi
if tc qdisc show dev "$interface" root | grep -q netem; then
    echo "$interface has a netem rule already" >&2; exit 1
fi

pass() { tc qdisc del dev "$interface" root 2>/dev/null || true; }
trap pass EXIT
trap 'exit 130' INT TERM HUP

for ms; do
    for (( n = 0; n < REPEATS; n++ )); do
        sleep "$PAUSE"
        tc qdisc replace dev "$interface" root netem loss 100%
        from=$EPOCHREALTIME
        sleep "$(printf '%d.%03d' $(( ms / 1000 )) $(( ms % 1000 )))"
        pass
        echo "$from dropped for $ms ms"
    done
done
