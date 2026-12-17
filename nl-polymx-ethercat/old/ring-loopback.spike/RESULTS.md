# Ring loopback: runs

## 2026-12-16, `polymx-qc`, safety tripped

Loop: output 4 of the EL2008 at ring index 5 to input 4 of the EL1008 at ring index 2 (terminal labels).
The 0.0.5 server container was stopped for the run and started again after it. Run in a privileged
container from the server's image, default scheduling (no `--priority`), 12 devices on the ring, ten
of them in PRE-OP.

    ring-loopback enp6s0 --out 5:3 --in 2:3 --period-us 1000 --edges 1000

```
period 1000 µs, 9726 periods in 9.7 s, scheduling default
edges measured 1000, discarded 0; exchanges failed 0; periods skipped 0
wake-up after the deadline: n 9726  min 12.2  median 50.6  p99 51.4  p99.9 53.2  max 54.3  (µs)
exchange, send to receive: n 9726  min 31.4  median 44.7  p99 47.4  p99.9 53.5  max 192.7  (µs)
rising edges, read back after: 2 periods: 500
rising latency at least: n 500  min 892.1  median 955.5  p99 957.5  p99.9 963.9  max 963.9  (µs)
rising latency at most: n 500  min 2039.2  median 2044.8  p99 2047.9  p99.9 2051.7  max 2051.7  (µs)
falling edges, read back after: 5 periods: 276, 6 periods: 224
falling latency at least: n 500  min 3951.4  median 3955.9  p99 4956.2  p99.9 4960.0  max 4960.0  (µs)
falling latency at most: n 500  min 5043.7  median 5045.3  p99 6045.8  p99.9 6050.1  max 6050.1  (µs)
```

Not explained by this run: why a falling edge takes about 3 ms longer than a rising one (the output's
switch-off time with nothing but the input on it, the input's filter, or both).

## 2026-12-17, `polymx-qc`, safety tripped, `SCHED_FIFO`

Same loop. The 0.0.5 server container had been stopped for about ten minutes. Run by the user with
`sudo` on the host, not in a container, with the binary rebuilt that day (`--priority` now uses
`pthread_setschedparam`; the earlier build's `sched_setscheduler` is a stub on musl and answered
"Function not implemented").

    sudo ./ring-loopback enp6s0 --out 5:3 --in 2:3 --period-us 1000 --edges 1000 --priority 80

```
period 1000 µs, 9621 periods in 9.6 s, scheduling SCHED_FIFO 80, memory locked
edges measured 1000, discarded 0; exchanges failed 0; periods skipped 0
wake-up after the deadline: n 9621  min 0.7  median 10.5  p99 10.8  p99.9 11.1  max 16.3  (µs)
exchange, send to receive: n 9621  min 263.4  median 272.6  p99 275.3  p99.9 281.8  max 338.9  (µs)
rising edges, read back after: 2 periods: 500
rising latency at least: n 500  min 709.1  median 727.2  p99 737.9  p99.9 738.0  max 738.0  (µs)
rising latency at most: n 500  min 2258.5  median 2272.6  p99 2283.0  p99.9 2284.8  max 2284.8  (µs)
falling edges, read back after: 5 periods: 381, 6 periods: 119
falling latency at least: n 500  min 3716.8  median 3727.9  p99 4727.9  p99.9 4737.0  max 4737.0  (µs)
falling latency at most: n 500  min 5262.0  median 5273.1  p99 6276.1  p99.9 6282.7  max 6282.7  (µs)
```

Against the run of 2026-12-16: the wake-up is about 40 µs less late; the terminals behave the same
(rising after 2 periods, falling after 5 or 6); the latency brackets are wider only because the
exchange is longer. Not explained: the exchange takes about 230 µs longer, with as little spread as
before. Three things differ between the two runs and were not separated: the scheduling, the host
in place of a container, and the time since the server last used the interface.

## 2026-12-17, four more runs: what makes the exchange longer

Same loop and command (`--period-us 1000 --edges 1000`), server stopped, safety tripped. Every run:
1000 edges, none discarded, no failed exchange, no period skipped, rising after 2 periods.

| Run | Where | Scheduling | Binary | Wake-up median / max (µs) | Exchange median / max (µs) | Falling after 5 / 6 periods |
|---|---|---|---|---|---|---|
| by the user | host, `sudo` | `SCHED_FIFO` 80 | 2026-12-17 | 10.5 / 16.3 | 272.6 / 338.9 | 381 / 119 |
| by the user | host, `sudo` | default | 2026-12-17 | 50.9 / 106.4 | 272.3 / 320.8 | 422 / 78 |
| | privileged container | default | 2026-12-17 | 51.0 / 51.8 | 272.0 / 284.7 | 440 / 60 |
| | privileged container | `SCHED_FIFO` 80 | 2026-12-17 | 10.4 / 12.7 | 272.5 / 408.0 | 460 / 40 |
| | privileged container | default | 2026-12-16 | 13.6 / 681.9 | 272.2 / 497.0 | 438 / 62 |

The container is the one the run of 2026-12-16 used: `docker run --rm --privileged --network host`
from the server's image, the binary as entry point.

- Host or container makes no difference.
- The scheduling changes the wake-up only.
- The binary makes no difference to the exchange: the one of 2026-12-16 measures 272 µs today, where
  it measured 44.7 µs on 2026-12-16.
- So the machine differs between the two days. It was booted on 2026-12-17 at 09:17. Its EtherCAT
  interface `enp6s0` is an `igb` card with `rx-usecs 3` (read with `ethtool -c`).
- Not verified: that the 228 µs are the card's interrupt moderation. As Claude remembers the `igb`
  driver, `rx-usecs 3` fixes the interrupt rate at 4000 per second on a link that is not 1 Gbit/s,
  which is one interrupt per 250 µs, and an EtherCAT link is 100 Mbit/s. What the setting was on
  2026-12-16 is not known. A run after `sudo ethtool -C enp6s0 rx-usecs 0` would show it.
- Not explained: the last run's wake-up (median 13.6 µs under default scheduling, with a 682 µs
  outlier), where the same binary gave 50.6 µs on 2026-12-16.

Start-up, timed on the last run from `docker run`: 3.5 s until the device list is printed (the
container's start, discovery and every device to PRE-OP), then 10.0 s until the summary, of which
9.6 s are the measurement.

## 2026-12-17, `rx-usecs 0`: the card's interrupt moderation was the 228 µs

Run by the user on the host with `sudo`, same command with `--priority 80`, same boot (09:17), after
`ethtool -C enp6s0 rx-usecs 0`. Read back afterwards with `ethtool -c`: `rx-usecs 0`; the link is
100 Mbit/s.

```
period 1000 µs, 9609 periods in 9.6 s, scheduling SCHED_FIFO 80, memory locked
edges measured 1000, discarded 0; exchanges failed 0; periods skipped 0
wake-up after the deadline: n 9609  min 0.8  median 10.9  p99 11.1  p99.9 11.4  max 16.9  (µs)
exchange, send to receive: n 9609  min 35.3  median 44.8  p99 46.3  p99.9 53.6  max 55.2  (µs)
rising edges, read back after: 2 periods: 500
rising latency at least: n 500  min 944.3  median 955.1  p99 965.6  p99.9 969.5  max 969.5  (µs)
rising latency at most: n 500  min 2027.9  median 2044.8  p99 2055.3  p99.9 2061.6  max 2061.6  (µs)
falling edges, read back after: 5 periods: 393, 6 periods: 107
falling latency at least: n 500  min 3941.3  median 3955.3  p99 4955.6  p99.9 4959.0  max 4959.0  (µs)
falling latency at most: n 500  min 5034.6  median 5045.1  p99 6045.2  p99.9 6054.6  max 6054.6  (µs)
```

- The exchange is back at the 2026-12-16 value (median 44.8 µs against 44.7 µs), and its maximum is
  55 µs where the earlier runs of the day had 285 to 497 µs.
- The edge latencies did not change: the terminals decide them, not the exchange.
- The setting does not survive a reboot. The card comes up with `rx-usecs 3`, so on 2026-12-16
  something had set it to 0 before the run; what did is not known.
- Not measured: the spike's start-up time with `rx-usecs 0`. The 0.0.5 server, one start each from its
  container's start time and its log (whole seconds): about 6 s to OP at 09:47 with `rx-usecs 3`, about
  3 s at 10:09 with `rx-usecs 0`.
