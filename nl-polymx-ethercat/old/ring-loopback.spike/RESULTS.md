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
