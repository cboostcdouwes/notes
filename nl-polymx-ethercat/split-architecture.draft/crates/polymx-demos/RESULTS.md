# polymx-demos: runs on hardware

## 2026-12-17, bench (a coupler only), `blinker`, shorter periods

This PC, `enp66s0` (`r8169`, 100 Mbit/s), through `ethercat-launch` with `--priority 80`, no core
isolated. `config/bench.toml` with only `period_us` changed, `--half` set to half a second of
cycles, about 3.6 s per run, one run per period. The ring has no process data: each cycle's frame
carries only EtherCrab's read of the coupler's state.

**The card's software interrupt coalescing was on during all of these** (`napi_defer_hard_irqs` 1,
`gro_flush_timeout` 20000, read from `/sys/class/net/enp66s0/` after the runs), so they are not the
minimum this PC can do. They are kept for comparison with a run with both at 0.

| Period (µs) | Cycles | Failed exchanges | Cycles overrun | Mean time between cycle starts | Longest between two cycles in a row |
|---|---|---|---|---|---|
| 1000 | 3162 | 0 | 0 | 1.000004 ms | 1.27 ms |
| 250 | 12588 | 0 | 0 | 249.999 µs | 475 µs |
| 200 | 15643 | 0 | 0 | 199.999 µs | 322 µs |
| 125 | 25149 | 0 | 3 | 125.014 µs | 463 µs |
| 100 | 31495 | 0 | 12 | 100.038 µs | 377 µs |
| 90 | 34903 | 0 | 45 | 90.116 µs | 959 µs |
| 80 | 39204 | 0 | 101 | 80.206 µs | 1.11 ms |
| 60 | 18881 | 88 | 43725 | 199.0 µs | 30.3 ms |
| 40 | 11094 | 111 | 83002 | 339.8 µs | 30.4 ms |

The last two columns come from the states the console saw; it does not see every cycle. A cycle is
counted as overrun only when a whole period passed before it started, so a cycle up to one period
late does not show in that column, only in the last one.

- 200 µs is the shortest period that ran without an overrun. 150 µs never started.
- Even at the periods without overruns single cycles started 0.1 to 0.3 ms late.
- Below 80 µs the cycle no longer holds its period and exchanges time out (30 ms each).

**Bus starts.** Of 49 starts in these sweeps 9 reached OP, the ones in the table. The others ended in the discovery:
`timeout: PDU`, `timeout: EEPROM`, or the TX/RX thread ending with `failed to decode raw PDU data
into type`. Independent of the period, which only takes effect after the start. The notes' `TODO.md`
has this card's coalescing breaking bus starts on this PC as a known item, with a udev rule that
does not hold.

## 2026-12-17, the same with the card's coalescing off

`napi_defer_hard_irqs` 0 and `gro_flush_timeout` 0, set by the user and read back before and after.
Everything else as above. The PC: 12 cores, none isolated, governor `powersave`, `intel_idle`.

**Bus starts.** 30 of 30 reached OP at the first try (9 of 49 with coalescing on).

One run of about 3.6 s per period:

| Period (µs) | Cycles | Failed exchanges | Cycles overrun | Mean time between cycle starts | Longest between two cycles in a row |
|---|---|---|---|---|---|
| 1000 | 3173 | 0 | 0 | 1.000002 ms | 1.09 ms |
| 500 | 6342 | 0 | 0 | 499.999 µs | 633 µs |
| 250 | 12617 | 0 | 0 | 249.999 µs | 610 µs |
| 200 | 15796 | 0 | 0 | 200.000 µs | 272 µs |
| 150 | 21003 | 0 | 1 | 150.007 µs | 475 µs |
| 125 | 25163 | 0 | 0 | 124.999 µs | 317 µs |
| 100 | 31588 | 0 | 13 | 100.041 µs | 355 µs |
| 90 | 34914 | 0 | 45 | 90.116 µs | 305 µs |
| 80 | 39025 | 0 | 172 | 80.352 µs | 325 µs |
| 70 | 44839 | 0 | 198 | 70.309 µs | 421 µs |
| 60 | 52397 | 0 | 176 | 60.201 µs | 331 µs |
| 50 | 62546 | 0 | 356 | 50.284 µs | 387 µs |
| 40 | 78659 | 0 | 624 | 40.313 µs | 338 µs |
| 30 | 98590 | 0 | 6925 | 32.106 µs | 644 µs |
| 20 | 98614 | 0 | 59187 | 32.000 µs | 836 µs |
| 10 | 100416 | 0 | 216854 | 31.593 µs | 670 µs |

Runs of 20 s, in the order they were made:

| Period (µs) | Cycles | Cycles overrun | Mean time between cycle starts | Longest between two cycles in a row |
|---|---|---|---|---|
| 250 | 82206 | 0 | 249.999 µs | 403 µs |
| 125 | 164380 | 20 | 125.015 µs | 462 µs |
| 100 | 205376 | 149 | 100.072 µs | 1.15 ms |
| 50 | 408438 | 2723 | 50.333 µs | 2.62 ms |
| 100 | 205187 | 289 | 100.140 µs | 1.32 ms |
| 50 | 408982 | 2216 | 50.270 µs | 654 µs |
| 125 | 164376 | 86 | 125.065 µs | 2.20 ms |
| 200 | 102753 | 6 | 200.011 µs | 700 µs |
| 150 | 136956 | 81 | 150.088 µs | 3.04 ms |
| 200 | 102795 | 2 | 200.003 µs | 619 µs |
| 250 | 82122 | 65 | 250.197 µs | 2.87 ms |

No exchange failed in any of them.

- One cycle on this ring takes about 32 µs: at 20 and 10 µs the cycle runs back to back at that
  rate. The mean holds the period down to 40 µs.
- What skips periods is not the period but single cycles that start late, by up to 3 ms, at every
  period (150, 250 and 50 µs all had one above 2.5 ms in 20 s). The same period gave 0 and 65
  overruns in two runs. So no period below a few milliseconds is free of skipped periods on this
  PC as it is. Where the late starts come from is not known.

**The TX/RX thread's priority.** The draft's `ethercat-txrx` thread runs under `SCHED_OTHER`
(listed with `chrt -p` during a run); only `ethercat-cycle` gets the priority. Three 20 s runs with
that thread set to `SCHED_FIFO` 79 from outside (`ethercat-launch chrt -f -p 79 <thread>`):

| Period (µs) | Cycles overrun | Longest between two cycles in a row | Without, from the table above |
|---|---|---|---|
| 125 | 15 | 464 µs | 20 and 86 |
| 100 | 58 | 395 µs | 149 and 289 |
| 50 | 1772 | 468 µs | 2723 and 2216 |

Fewer each time, but one run each against a spread that large does not settle it.

## 2026-12-17, bench (a coupler only), SDO reads through the port's mailbox

`blinker` on `config/bench.toml`, 1 ms period, `--priority 80`, coalescing off; the reads typed as
`sdo` lines into the console.

| Read | Reply |
|---|---|
| Position 0 (the coupler), objects `0x1018:1` and `0x1000:0` | `bus: mailbox: device has no read (subdevice in) mailbox`, in the cycle after the request |
| Position 1 (nothing there) | `no device at that ring position` |
| 40 reads of the coupler typed in one cycle | 18 answered as above, 22 refused at once with `the mailbox queue is full` |

Every accepted read got exactly one reply. The cycle ran on: no failed exchange and no overrun in
either run, longest 1.16 ms between two cycles in a row.

The coupler has no mailbox, and EtherCrab refuses such a read before it sends a frame. So this
covers the port's queue, the mailbox thread and the reply's way back, and no CoE traffic. On the
simulated ring the same lines give an object's bytes (`sdo 3 0x1018 2` on `config/machine.toml`:
the product code) and an abort code for an object the device does not have.

## 2026-12-21, where the late cycle starts come from

Coalescing off, `--priority 80`, 125 µs, 20 s per run. "Busy" is one `SCHED_OTHER` busy-loop
pinned to each of the 12 cores, started after the thread priorities were set; the TX/RX thread
set with `chrt -f -p 79` 1.5 s after the start.

| TX/RX thread | Load | Cycles overrun | Longest between two cycles in a row |
|---|---|---|---|
| `SCHED_OTHER` | busy | 13140 | 5.18 ms |
| `SCHED_FIFO` 79 | busy | 4 and 2 | 422 and 315 µs |
| `SCHED_OTHER` | idle | 34 | 885 µs |
| `SCHED_FIFO` 79 | idle | 23 | 536 µs |

The same without EtherCAT, a scratch C program: a `SCHED_FIFO` 80 thread wakes every 125 µs at
an absolute deadline, wakes a second thread through an eventfd and waits for its answer, as the
cycle thread waits for the TX/RX thread.

| Second thread | Load | Longest round trip | Round trips over 1 ms |
|---|---|---|---|
| none (wake-up only) | idle / busy | 156 µs / 38 µs late | 0 / 0 |
| `SCHED_OTHER` | idle, four runs | 2.8 ms, then 0.30, 0.27, 0.41 ms | 2, then 0 |
| `SCHED_OTHER` | busy | 5.4 ms | 124 |
| `SCHED_FIFO` 79 | idle, four runs | 0.29 to 0.39 ms | 0 |
| `SCHED_FIFO` 79 | busy | 14 µs | 0 |

- **The milliseconds:** every exchange waits for the TX/RX thread, and the draft leaves it under
  `SCHED_OTHER`. When another runnable task shares its core, it waits for that task's time slice;
  how often depends on what else the PC runs, hence the spread between runs.
- **The rest, up to about 0.5 ms, only when the PC is idle:** the busy-loops remove it. That fits the
  wake-up of idle cores: C2 and C3 on this CPU list 151 and 1034 µs exit latency, governor
  `powersave`. Not confirmed: holding `/dev/cpu_dma_latency` at 0 needs root.
- Not shown to matter: `ksoftirqd/4` (the card's interrupt is on CPU 4; busy-loops everywhere but CPU 4
  still gave milliseconds while the TX/RX thread was `SCHED_OTHER`) and the `async-io` thread
  (realtime as well, no change). Both checks predate the fix to the measurement and were not
  repeated with it.
- The earlier TX/RX-thread check above ran without load, so it saw mostly the idle part.

**Idle-state wake-ups confirmed** (the user, 2026-12-21, as root): the scratch program with a
`SCHED_FIFO` second thread and `/dev/cpu_dma_latency` held at 0, PC idle: longest round trip
88.8 µs, none over 0.1 ms (0.27 to 0.41 ms without). Wake-ups: 3 over 0.1 ms, longest 255 µs.

**With the TX/RX thread under `SCHED_FIFO`** (`EthercrabBus::open` takes the cycle thread's
priority, 80 here; nothing set from outside), same runs:

| Load | Cycles overrun | Longest between two cycles in a row |
|---|---|---|
| busy | 27 | 533 µs |
| idle | 13 | 348 µs |

**What is left, split per part of the cycle** (2026-12-21): a copy of the draft in the scratchpad,
not in the notes, measured per cycle how late the cycle thread woke, how long the exchange took
(`Bus::exchange`, normally about 30 µs) and the rest of the cycle. 125 µs, 20 s per run, TX/RX
thread realtime as above; "CPU 4" is both threads pinned to the core the card's interrupt is on.

| Load | Threads | Cycles overrun | Exchanges over 0.1 ms | Longest exchange | Wake-ups over 0.1 ms | Longest gap |
|---|---|---|---|---|---|---|
| busy | anywhere | 62, 7 | 560, 491 | 406, 359 µs | 12, 0 | 493, 360 µs |
| busy | CPU 4 | 1, 0 | 131, 236 | 275, 219 µs | 0, 28 | 276, 327 µs |
| idle | anywhere | 12, 55 | 312, 981 | 561, 442 µs | 470, 36 | 562, 444 µs |
| idle | CPU 4 | 10, 41 | 728, 695 | 324, 326 µs | 42, 62 | 417, 431 µs |

The rest of the cycle stayed under 0.2 ms in every run. The card's own interrupt moderation is
off (`ethtool -c`: `rx-usecs 0`, `rx-frames 1`).

- Most of what is left is the exchange: the frame's way back through the card's interrupt, the
  kernel's receive work on CPU 4, the TX/RX thread and the wake-up of the cycle thread.
- With busy cores, keeping it all on one core cut the overruns to 0 and 1: wake-ups across cores
  cost part of it.
- With idle cores, pinning does not help: the core itself has to wake up, which fits the
  idle-state result above.
- Left over pinned and busy: exchanges and wake-ups up to about 0.3 ms, a few hundred per 20 s.
  The probe without a card shows the same order. Where in the kernel needs tracing as root.

**The same, idle, with `/dev/cpu_dma_latency` held at 0** (by the user, as root, during the runs):

| Threads | Cycles overrun | Exchanges over 0.1 ms | Over 0.2 ms | Longest exchange | Wake-ups over 0.1 ms | Longest gap |
|---|---|---|---|---|---|---|
| CPU 4 | 0, 3, 0 | 743, 774, 749 | 2, 23, 13 | 231, 348, 220 µs | 8, 6, 3 | 280, 350, 244 µs |
| anywhere | 2 | 784 | 7 | 372 µs | 2 | 373 µs |

- Blocking the deep idle states takes the PC idle to what busy cores gave: overruns 0 to 3 at
  125 µs. Pinning adds little once the cores don't sleep.
- About 750 exchanges per 20 s (about 37 a second) take just over 0.1 ms in every run, with or
  without pinning: a steady share, mostly under 0.2 ms. Not looked into.

## 2026-12-24, bench (a coupler only), `client_latency`

From a gRPC client on this PC giving a command to it seeing the change the command caused. The
coalescing off, the build optimized, `config/bench.toml`; for the last row a copy with a 10 ms
period. Times in ms.

| Run | Rounds | Least | Median | Mean | 99% | Most |
|---|---|---|---|---|---|---|
| 1 ms, simulated ring | 2000 | 0.116 | 0.795 | 0.803 | 1.729 | 2.090 |
| 1 ms, bench | 2000 | 0.110 | 0.706 | 0.723 | 1.455 | 1.643 |
| 1 ms, bench, `--priority 80` | 2000 | 0.102 | 0.679 | 0.684 | 1.331 | 1.633 |
| the same again | 2000 | 0.110 | 0.766 | 0.773 | 1.508 | 1.621 |
| 10 ms, bench, `--priority 80` | 1000 | 0.272 | 5.955 | 5.884 | 10.989 | 11.361 |

- The change was always of the cycle that applied the command, and the client saw it 0.01 ms after
  the outcome or less, on average.
- The commands are spread evenly over the cycle, so half a period of the mean is waiting for the
  next cycle. The rest is 0.2 to 0.3 ms at 1 ms and 0.9 ms at 10 ms. A read, which waits for no
  cycle, took 0.14 to 0.17 ms on average on the bench at 1 ms and 0.62 ms at 10 ms.
- The two runs with `--priority 80` differ as much from each other as from the one without it.
- Not in the times: an output, a wire and an input. Client and server are in one process, and the
  client is written in Rust, so these are not the times of the Python client.

## 2026-12-28, bench (a coupler and an EL2008), `client_latency`

As on 2026-12-24, now also with the terminal's first output, and with the cycle's own figures. Every
row is one run's 2000 commands (500 at 10 ms). Times in ms.

| Run | Command to | Least | Median | Mean | 99% | Most |
|---|---|---|---|---|---|---|
| 1 ms | virtual signal, effect seen | 0.097 | 0.630 | 0.661 | 1.294 | 1.585 |
| 1 ms | output, received by the terminal | 1.106 | 1.677 | 1.689 | 2.316 | 2.503 |
| 1 ms, `--priority 80` | virtual signal, effect seen | 0.103 | 0.648 | 0.675 | 1.322 | 1.479 |
| 1 ms, `--priority 80` | output, received by the terminal | 0.994 | 1.672 | 1.691 | 2.393 | 4.462 |
| the same again | virtual signal, effect seen | 0.106 | 0.640 | 0.660 | 1.326 | 3.668 |
| the same again | output, received by the terminal | 0.895 | 1.670 | 1.673 | 2.298 | 6.557 |
| 10 ms, `--priority 80` | virtual signal, effect seen | 0.224 | 5.464 | 5.521 | 10.564 | 10.971 |
| 10 ms, `--priority 80` | output, received by the terminal | 10.214 | 15.540 | 15.524 | 20.462 | 20.985 |

- "Received by the terminal" is when the client has the command's outcome. It always came one cycle
  after the one that took the command. The way back to the client is in the time, the output's own
  switching time is not.
- No exchange failed and no cycle overran. At 1 ms a cycle started at most 0.49 ms late, an exchange
  took at most 0.57 ms and a whole cycle at most 0.57 ms.
- So the times above 3 ms do not come from the cycle: it was on time while they happened. Single
  reads, which wait for no cycle, took up to 3.1 ms in the same runs. The time is lost between the
  cycle and the client: the pump, gRPC or the client's thread, none of which runs at a realtime
  priority. Which of them was not looked into. The PC had other work (load about 2.5).

## 2026-12-28, bench (a coupler and an EL2008), faults

`blinker` on `config/bench.toml`, 1 ms, `--priority 80`, `BenchOutput` on.

**The server is killed** (`SIGKILL`, four times). The terminal's process data watchdog expired
100 ms after the kill each time (registers `0x0440` and `0x0442`, read about every millisecond
without starting the ring), and the output's LED went out.

**The server is paused for 300 ms** (`SIGSTOP`, `SIGCONT`). The watchdog expired during the pause, so
the output was off for about 200 ms and then came back by itself. The server counted 0 failed
exchanges. The EL2008 stays in OP when its watchdog expires, so `all_op` in `exchange` cannot show it.
Only the overruns (299) tell that something happened.

**The network cable is unplugged and plugged back in.**

| TX/RX loop of EtherCrab | Unplugged | Commands meanwhile | After plugging in |
|---|---|---|---|
| `tx_rx_task_io_uring`, the draft's | 10 s | rejected, `NotExchanging` | Never recovered: every exchange failed for the 55 s until the server was stopped, and no frame left the PC |
| `tx_rx_task`, in a scratch copy, the one 0.0.5 uses on Linux | 8 s | rejected, `NotExchanging` | Commands applied again at the next try, within 0.5 s; the LED came back on |

- The cause is in EtherCrab 0.7.1, `src/std/io_uring.rs`: after sending, the loop waits with
  `submit_and_wait(sent * 2)` for each frame to be written and to come back, without a time limit. A frame that is lost never comes back, so the loop
  never sends again. By the code one lost frame is enough; only the cable was tried.
- After the recovery the output takes its last commanded level again without a new command.

One bus start of about 25 that day failed in the start (`timeout: EEPROM`), one second after the run
before it ended. The next one worked.

## 2026-12-28, the same bench, `comet`

On a machine file with the five lamps on the EL2008's first five channels. The spot runs along the
LEDs with a visibly fading tail. 46870 cycles, no failed exchange, no overrun.

## 2026-12-28, the same bench, shorter periods with real output data

`blinker`, `--priority 80`, coalescing off. No exchange failed in any run.

| Period (µs) | Run | Cycles overrun | Mean time between cycle starts | Longest between two cycles in a row |
|---|---|---|---|---|
| 1000 | 3 s | 0 | 1.000 ms | 1.16 ms |
| 500 | 3 s | 0 | 500.0 µs | 765 µs |
| 250 | 3 s | 0 | 250.0 µs | 588 µs |
| 200 | 3 s | 0 | 200.0 µs | 328 µs |
| 150 | 3 s | 0 | 150.0 µs | 322 µs |
| 125 | 3 s | 1 | 125.0 µs | 437 µs |
| 100 | 3 s | 22 | 100.1 µs | 353 µs |
| 80 | 3 s | 131 | 80.3 µs | 328 µs |
| 60 | 3 s | 271 | 60.3 µs | 451 µs |
| 50 | 3 s | 375 | 50.3 µs | 430 µs |
| 40 | 3 s | 949 | 40.6 µs | 479 µs |
| 30 | 3 s | 11730 | 34.2 µs | 405 µs |
| 250 | 18 s | 0 | 250.0 µs | 446 µs |
| 200 | 18 s | 0 | 200.0 µs | 376 µs |
| 100 | 18 s | 41 | 100.0 µs | 477 µs |

One cycle now takes about 34 µs at the least, against 32 µs with the coupler alone. The late starts
of up to 3 ms of 2026-12-17 did not occur; the TX/RX thread has the cycle's priority since.

## 2026-12-28, the same bench, where the client's late answers come from

A scratch copy of the draft that notes the time at each step of a command, 1 ms, `--priority 80`. The
times are of everything outside the cycle: client to service, service to queue, cycle to pump, pump
to service, service to client. In µs.

| Run | Commands | Median | 99% | 99.9% | Most | Above 1 ms |
|---|---|---|---|---|---|---|
| Two runs, PC as it was | 32000 | 168 and 221 | 564 and 622 | 683 and 722 | 888 and 1176 | 2 |
| 12 busy loops beside it (one per core) | 6000 | 167 | 1665 | 2813 | 12288 | 401 |
| the same, client and server threads at `SCHED_FIFO` 10 | 6000 | 131 | 193 | 331 | 364 | 0 |

- The late answers are ordinary threads waiting for a processor that other work holds. No step
  stands out: each thread that has to be woken can be late. A thread that got a realtime priority was
  not late, also on a busy PC.
- The outliers of 3 to 7 ms of the runs earlier that day were not caught in the act; they are what
  the busy PC produces.
- On an idle PC single steps take about 250 µs instead of 10 to 50 µs. On the busy PC with realtime
  priority these are gone, which fits processors waking from idle states.
- The cycle itself was not disturbed by the load: no overrun, at most 0.09 ms late at normal
  priority of the rest.

## 2026-12-28, the same bench, EtherCrab's two TX/RX loops compared

One scratch binary that runs either loop, `client_latency`, 1 ms, `--priority 80`, both loops on the
same thread at that priority, the runs alternated. Every cycle is counted, not only the longest per
second. "Busy" is 12 busy loops beside it, one per core. Times in µs, per run in the order made.

| Loop | PC | Cycles | Started late, 99.9% / most | Exchange, median / 99% / 99.9% / 99.99% / most | Overruns |
|---|---|---|---|---|---|
| `io_uring` | as it was | 58469 | 212 / 394 | 51 / 150 / 260 / 402 / 576 | 0 |
| `io_uring` | as it was | 57466 | 46 / 279 | 77 / 386 / 458 / 529 / 581 | 0 |
| `io_uring` | as it was | 56733 | 46 / 261 | 72 / 122 / 195 / 421 / 551 | 0 |
| `io_uring` | as it was | 57227 | 155 / 276 | 68 / 277 / 376 / 501 / 572 | 0 |
| plain | as it was | 54254 | 96 / 318 | 38 / 169 / 374 / 578 / 634 | 0 |
| plain | as it was | 55615 | 165 / 351 | 70 / 182 / 326 / 470 / 557 | 0 |
| plain | as it was | 53635 | 29 / 271 | 38 / 99 / 182 / 208 / 307 | 0 |
| plain | as it was | 56773 | 75 / 868 | 53 / 141 / 205 / 425 / 3030 | 3 |
| `io_uring` | busy | 29238 | 57 / 204 | 48 / 216 / 348 / 405 / 432 | 0 |
| `io_uring` | busy | 31524 | 24 / 150 | 54 / 107 / 205 / 249 / 431 | 0 |
| plain | busy | 29851 | 32 / 899 | 59 / 152 / 219 / 2313 / 2874 | 4 |
| plain | busy | 30971 | 159 / 895 | 59 / 170 / 410 / 1375 / 2879 | 3 |

- Up to 99.9% the loops are alike. Beyond it they are not: with the plain loop single exchanges took
  up to 3 ms, in all runs with a busy PC and in one of the four others: 10 overruns in 281099 cycles,
  against none in 290657 with `io_uring`, whose longest exchange was 0.58 ms.
- Not examined: why. A candidate is `async-io`'s own thread, which has no realtime priority, and
  whose reactor the plain loop waits on.
- No exchange failed in any run. One start of the first `io_uring` run ended early; its reason was
  overwritten by the repeat.
- The client's latency does not tell the loops apart: means of 0.64 to 0.79 ms for the virtual signal on the PC as it was.
- The plain loop's recovery from a pulled cable was seen once (above) and not repeated.

## 2026-12-29, the same bench, a TX/RX loop without either fault

As the comparison of 2026-12-28. "Poll" is a trial loop of about 70 lines on EtherCrab's own `PduTx`
and `PduRx` (`tx-rx-loop.spike/poll_loop.rs` in the notes): one thread waits with `poll()` for the
socket or for a frame to send, and a frame that does not come back is waited for by nobody but the
exchange, which has a time limit. "Plain, helper raised" is the plain loop with `async-io`'s thread set to
`SCHED_FIFO` 80 from outside after the start.

| Loop | PC | Cycles | Exchange, 99.9% / 99.99% / most (µs), per run | Overruns |
|---|---|---|---|---|
| `io_uring` | busy | 65341 | 194 / 352 / 458, 186 / 204 / 237 | 0 |
| plain | busy | 62994 | 221 / 2214 / 4161, 195 / 411 / 832 | 7 |
| plain, helper raised | busy | 63180 | 187 / 279 / 370, 193 / 345 / 1052 | 0 |
| poll | busy | 69337 | 186 / 208 / 432, 194 / 257 / 337 | 0 |
| `io_uring` | builds running at times | 230861 | 413 / 801 / 1705, 461 / 511 / 701, 240 / 394 / 432, 452 / 511 / 714, 228 / 466 / 567 | 0 |
| poll | builds running at times | 169383 | 249 / 464 / 2708, 206 / 422 / 484, 204 / 452 / 511, 223 / 321 / 431 | 2 |

- The poll loop's times are like `io_uring`'s, but for one stall of 2.7 ms with the 2 overruns. It came while
  builds loaded the PC; `io_uring`'s longest, 1.7 ms, came in the run right after it.
  One stall does not tell whether the loop or the load caused it.
- The plain loop had no overrun once `async-io`'s thread had the priority. That fits that thread as the cause
  of its stalls; two runs do not prove it.
- **Cable out for 3 to 5 s, three times, poll loop:** commands were rejected while it was out and applied
  again within 0.1 s of the link coming back, each time; the LED came back on each time.
- Bus starts still fail at times with `timeout: EEPROM`, with `io_uring` and with the poll loop alike.

## 2026-12-29, a command's outcome that never comes

One run ended with the client waiting more than 5 s for an answer while the ring exchanged normally.

- The cause is in the front end's pump (`ethercat-frontend/src/pump.rs`, `run`): it takes the new clients in,
  then reads the events, and `Events` gives also those that arrive while it is read. A client that connects and gives
  a command after the first step can have its outcome read in the second, before the pump knows the client. The
  outcome is dropped, and the client waits for good. Each gRPC `Command` call is such a new client.
- Shown on the simulated ring with a wait of 0.6 and of 1.5 ms between the two steps: a run fails at once.
  With the requests also taken in before each event, both runs passed.
- Two attempts before that run ended without a message; their cause is not known.

**The same after the fix** (`Updates::wait` bounds an update's events; the draft as of 09:49):

- With the wait of 0.6 and of 1.5 ms put back in, simulated ring: 3000 commands each, every outcome came. The version
  before the fix failed again at 1.5 ms, and this time passed at 0.6 ms.
- On the bench with 24 busy loops on the 12 cores: 6000 commands, every outcome came, no failed exchange, no overrun.
- Two more bench runs failed at the start: another program was on the ring at the same time.
- Repeated twice with the bench free and 12 busy loops: 6000 commands each, every outcome came, no failed exchange, no
  overrun.

## 2026-12-29, the same bench, the plain loop with its helper thread at the priority from the start

`async-io` starts its thread at its first use, and a thread takes over the priority of the one that starts it. In
this scratch version a short-lived thread at the cycle's priority uses `async-io` first, before the bus is opened. No
`unsafe` is needed. Three runs with 12 busy loops, `async-io`'s thread seen at `SCHED_FIFO` 80 in each:

| Cycles | Started late, 99.9% / most (µs) | Exchange, median / 99.9% / 99.99% / most (µs) | Overruns |
|---|---|---|---|
| 34401 | 25 / 126 | 48 / 184 / 244 / 295 | 0 |
| 33040 | 20 / 111 | 48 / 169 / 213 / 299 | 0 |
| 33036 | 20 / 134 | 47 / 190 / 223 / 239 | 0 |

- The plain loop without this had 14 overruns in 123816 cycles with a busy PC, and exchanges of up to 4.2 ms.
- **Cable out three times** (3.3, 2.2 and 1.6 s without a link), same scratch version, no extra load: commands were
  rejected while it was out and applied again within 0.1 s of the link coming back, each time; the LED came back on
  each time. No error from the loop.

## 2026-12-29, the same bench, the plain loop as it is in the draft

The draft with the switch in (`bus/ethercrab.rs`, the loop and its error handling read and the same as in the scratch
version above). 1 ms, `--priority 80`, 12 busy loops during the first 27 s of each run of about 35 s, other builds on
the PC too.

| Run | Started late, most (µs) | Exchange, longest (µs) | Cycle, longest (µs) | Failed exchanges | Overruns |
|---|---|---|---|---|---|
| 1 | 117 | 393 | 464 | 0 | 0 |
| 2 | 139 | 356 | 360 | 0 | 0 |
| 3 | 237 | 1078 | 1090 | 0 | 0 |

- About 105000 cycles in all, counted from the duration. An overrun counts only when a whole period is missed, so
  run 3's cycle of 1090 µs is none.
- With a priority `async-io`, `ethercat-txrx` and `ethercat-cycle` run at `SCHED_FIFO` 80, and no `async-io-start`
  thread is left. Without one all run under the default policy.
- From starting the program to a running ring, five starts each: 0.84 to 0.97 s with a priority and the start's check,
  0.73 to 1.25 s without.

## 2026-12-29, a terminal that drops off the ring

EK1100, EL9410 (undeclared), EL2008. The EL2008 gets its bus power from the EL9410; the EL9410's 24 V was pulled twice,
for about 10 s each, while `blinker` ran on the draft as above and an output was commanded every 0.25 s. A listener on
the same interface read the frames that came back.

| | Before the pull | From the first pull to the end (about 67 s) |
|---|---|---|
| Working counter of the process data | 2 | 0 |
| EL2008's status read | OP, answered | 0, not answered |
| The draft: failed exchanges, overruns | 0, 0 | 0, 0 |
| The draft: commands of the output | applied | applied, 262 of 262 from cycle 35500 on |

- **The draft reports a lost terminal's commands as applied.** `exchange` checks only `all_op`, and EtherCrab 0.7.1
  puts an unanswered status read in as state 0, which `all_op` does not see beside a device in OP.
- **The terminal did not come back by itself** with its power. A new start found all three devices again. The likely cause is
  that it starts in INIT without the station address the start gave it (from how EtherCAT works, not read out).
- 0.0.5 compares the working counter with the one it learned (`exchange_integrity.rs`); it was not run in this test.

## 2026-12-29, an output wired to an input

EK1100, EL2008, EL9410; the EL2008's channel 2 feeds the EL9410's power contact input (Up), whose undervoltage bit is
then a real input. Not the draft: a small EtherCrab program that exchanges back to back (43 µs each, 345985
exchanges, none failed), 50 changes each way. From setting the output to seeing the bit change:

| Change | Shortest (ms) | Median (ms) | Longest (ms) |
|---|---|---|---|
| on | 4.86 | 4.88 | 13.59 |
| off | 4.38 | 4.40 | 9.66 |

- Nearly all of it is most likely the EL9410's own detection of the voltage, so this setup shows that an output's effect comes
  back, not how fast the server is. That needs the EL1008.
- The longest times were not looked into.

## 2026-12-29, the draft with the working counter check, healthy ring

EK1100 and EL2008 declared, an EL9410 behind them undeclared; `blinker`, 1 ms, `--priority 80`, 12 busy loops for 34 s
of the run. The start logs working counter 2, which a listener also saw on the returned frames. 47276 cycles, no failed exchange, no
overrun, all 178 commands of the output applied. A terminal that drops off has not been tried with it yet.

## 2026-12-29, `client_latency` over a wire from an output to an input

The wiring of "an output wired to an input" above. A scratch copy of the draft with the EL9410 as an input terminal and
a third signal pair in `client_latency`; 1 ms, `--priority 80`, 1500 commands each, over gRPC on the same PC. No failed
exchange, no overrun. The working counter was 3, as the draft's rule gives for these three devices.

| From giving the command to | Least (ms) | Mean (ms) | 99% (ms) | Most (ms) |
|---|---|---|---|---|
| the outcome of the wired output | 0.834 | 1.709 | 2.225 | 2.545 |
| the client seeing the wired input change | 4.954 | 5.710 | 6.241 | 7.234 |
| for comparison: the client seeing the virtual signal follow | 0.104 | 0.661 | 1.197 | 1.473 |

The input changed 4 or 5 cycles after the outcome. Most of that is the EL9410, which took 4.4 to 4.9 ms by itself.

## 2026-12-29, a terminal that drops off the ring, with the working counter check

The setup of "a terminal that drops off the ring" above, on the draft with the check; the 24 V was pulled once for about
10 s and put back about 10 s before the end.

- The working counter went from 2 to 0 after 16499 exchanges. The draft counted 19867 failed exchanges of 36365 cycles: every one from the
  loss to the end. No overrun.
- All 79 commands of the output from then on were rejected with `NotExchanging`; none was reported applied.
- It stayed failed after the power was back, as decided. A new start found all three devices.
- Not read: the target `bus.exchange_failed` itself.

## 2026-12-29, the EL9410's driver on the ring

EK1100, EL9410, EL2008, all declared; the draft's driver (`Shape::Conditions`) in a scratch copy of the draft; the power contacts'
input unconnected. `power_contacts_undervoltage` was on and `bus_supply_undervoltage` off from the start, working counter 3. When the
supply was taken away `bus_supply_undervoltage` came on, and 328 cycles of 1 ms later the exchange failed. A failed
exchange changes no reading, so the condition stayed on as last read until the restart, which showed it off again.

## 2026-12-29, setting the ring up again in one process

EK1100 and EL2008. Not the draft: a small EtherCrab 0.7.1 program (`tx-rx-loop.spike/ring_restart_in_one_process.rs` in the notes)
that runs `MainDevice::init`, SAFE-OP and OP again on the same `MainDevice`, with EtherCrab's plain TX/RX loop and the draft's
time limits, but 200 ms for the EEPROM. An exchange counts as whole at working counter 2 with all in OP. No realtime priority.

- **Undisturbed:** 50 of 50 rounds reached OP, no error. Median 481 ms for the discovery and 212 ms to SAFE-OP; OP then took
  under 1 ms. From the last exchange to the first of the next round: 686 to 796 ms.
- **Four outages**, by the network cable and by the bench's 24 V, each done at least once: the ring was in OP again each
  time without a restart of the process, 4.8 to 9.4 s after the first failed exchange, the outage included. The last,
  successful set-up took 691 to 702 ms. While the ring was away it was tried about every 230 ms, and every try failed with
  a PDU timeout; no other error came. All exchanges after each return were whole.
- **The output's LED** went out in both cases and came back on, because the program commands it on again.
- **Frames:** the many tries that timed out used up none of the 16 frames for good: the later set-ups worked.
- **Not tried:** the draft itself, drives and other devices with a mailbox, a terminal that drops off alone, and an SDO in
  progress when the ring is set up again.

## 2026-12-30, a paused server and the loss of control

EK1100 and EL2008, the draft with the first step of `failure-fallback.md`, `--priority 80`, the output held on; `SIGSTOP`
to the process, then `SIGCONT`; a listener on the interface saw the sent frames. At 1 ms and at 10 ms alike:

| Paused for | Times at each period | Output | In the log |
|---|---|---|---|
| 20 to 75 ms | 25 | stays on | no loss of control |
| 85 to 100 ms | 15 | off, and stays off until a new command | lost, "the server itself was late", then back |
| 300 and 1000 ms | 8 | the same | the same |

- **The first frame after a pause of 100 or 300 ms already carries the output off** (18 of 18); after 60 ms it carries it on.
- `SIGTERM` with the output on: the process ended after 0.02 to 0.06 s, and the last frames carried the output off.
- Read back over gRPC and from the frames; nobody looked at the LED.

## 2026-12-30, the network cable out and the loss of control

The setup of "a paused server and the loss of control", at 1 ms and at 10 ms. The cable was pulled by hand while a client held
the output on; a client commanded it about every 0.2 s while the cable was out.

- **Out for about 1.7 s, 5 times:** every command meanwhile was refused as `not_in_control` (8 each time). The log said "no frame came back
  from the ring", then that control was back after 1.7 to 1.8 s. The first frame that went out again carried the output off, and it stayed
  off for the 5 s until a new command.
- **Out for longer, once at each period:** all 49 commands were refused. `SIGTERM` after 14 s, with the cable still out: the process ended after
  4.07 s, both times. A new server started once the cable was back.
- **An outage below the limit cannot be made with the cable:** the shortest was 1.7 s, most likely the link's own setting up. The
  pauses of the server are the only test of a short disturbance on a real ring.
- The output's LED went off at each pull and stayed off for the 5 s after each short outage (seen by the user). How soon the terminal
  let go of it was not measured.

## 2026-12-30, an hour undisturbed

The same setup at 1 ms, the last 5 minutes with one busy loop per core; other work, builds among it, ran on the PC throughout. No loss of
control was logged. The cycle missed 8 deadlines of 3.6 million; the longest delay was a wake-up 4.2 ms late, far below the limit of 80 ms.

## 2026-12-30, frames dropped by the kernel for short times

The draft with both steps of `failure-fallback.md`; EK1100 and EL2008, output held on. `bench-frame-drop/drop_frames.sh` in the notes had the
kernel drop every sent frame while the link stayed up, 5 times for each stated time. The real drops were longer by the time `tc` takes,
which was not measured. "Silent" is the time between two frames that came back.

| Stated drop | Silent at 1 ms | Lost control at 1 ms | Silent at 10 ms | Lost control at 10 ms |
|---|---|---|---|---|
| 20 ms | 61 ms | 0 of 5 | 40 to 70 ms | 0 of 5 |
| 50 ms | 91 ms | 5 of 5 | 70 to 100 ms | 4 of 5 |
| 60 to 75 ms | 91 to 151 ms | 15 of 15 | 100 ms | 15 of 15 |
| 85 and 100 ms | 121 to 151 ms | 10 of 10 | 130 to 160 ms | 10 of 10 |
| 300 ms | 332 to 362 ms | 5 of 5 | 341 ms | 5 of 5 |

- **The silence goes up in steps of 30 ms**, since the cycle waits that long for each lost frame before it sends the next. Two lost frames
  in a row are survived, a third passes the limit of 80 ms.
- In every case control was lost exactly when the silence was over 80 ms, and the first frame that came back then carried the output off.

## 2026-12-30, the ring set up again on the draft itself, and a fault it showed

EK1100 and EL2008 at 1 ms, output held on, a register of the EL2008 read about every 0.1 s during each outage. The EL2008 gets its supply
through the EK1100, so it cannot be switched off alone.

| What the user did | Set up again | From the first frame back to control | Output |
|---|---|---|---|
| The whole bench off and on, twice | yes, once each | 1.62 s and 1.77 s; the set-up itself kept the cycle's frames away for 1.12 s and 1.26 s | off until a new command |
| The cable out and in | no | at once | off until a new command |
| The whole bench off and on, the cable out about 0.5 s after the first frame, and in again | never | **never: no frame was sent any more** | stayed off |

- In the first two cases both devices had their condition `not_answering`, from the first frame back to the set-up. A register read failed with "timeout: PDU" on
  the silent ring, with "working counter expected 1, got 0" after that and with "the ring is being set up again" during the set-up; after it, it worked.
- The longest cycle of an outage was 32 to 33 ms, of which 30 ms is the wait for a lost frame.
- **The fault:** the log ended with "Failed to claim receiving frame 0: expected state Sent, but got None", "invalid PDU index 0" and "EtherCAT TX/RX on enp66s0 ended". By
  the code: a frame came back after the 30 ms it is waited for, its place was free by then, and EtherCrab 0.7.1's loop ends with an error on that
  (`std/unix/mod.rs`, `TxRxFut::poll`). Nothing starts the loop again, so the ring stays silent, while the server goes on to serve and to refuse
  commands. The process did not end by itself.
- Not known: which frame was late and why. Any frame later than 30 ms does the same, whether control was lost before or not.

## 2026-12-30, one terminal lost while the rest goes on, caused through its registers

The same setup and draft. The EL2008 was brought into the state by writing its registers through the debug access, since its supply cannot be switched alone.

| What was written to the EL2008 | Noticed as | To control again |
|---|---|---|
| State SAFE-OP, or INIT (0x0120), once each | "without every device having taken part"; no condition, no name in the log | 1.63 s, after a set-up |
| FMMUs off (0x060C, 0x061C), INIT, address 0 (0x0010): as after a power loss, assumed | `EL2008@1.not_answering` after 0.44 s, the EK1100's not; the log names the EL2008 | 1.40 and 1.55 s, after a set-up |
| INIT and address 0, FMMUs left on | **nothing: in control, commands applied**, for the 30 s until the server was ended | none needed, by its view |
| "RES" to 0x0040, a byte per frame | nothing happened | |

- The third row is not something a power loss leaves behind. It shows what `exchange` cannot see: a device whose state read goes unanswered while its process data
  still counts.
- **The longest cycle, looks and set-up included, was 158 to 229 us** where no frame was lost. A set-up does not hold the cycle up.
- `SIGTERM` at 0, 0.2, 0.5 and 0.8 s into a set-up: the process ended after 1.03, 0.82, 0.47 and 0.11 s, so it finishes the set-up first.
- One start of about ten failed with "discovering the ring: timeout: PDU"; the next one, 4 s later, worked. Not looked into.

## 2026-12-30, many debug panels on one simulated server

Not on hardware: `polymx-server --sim` with `first-step/machine.toml`, release build, ring and machine at rest. The server was held to two cores and 2 GB, the clients
to six other cores and 5 GB, on an otherwise idle laptop. "Command" is `set("Green", …)` by one more client, for 3 s at each step. No cycle was missed at any step.

| Panels | Command, middle / 99 % | Server's CPU | Server's memory |
|---|---|---|---|
| none | 19 / 20 ms | 5 % of a core | 7 MB |
| 300 `ethercat-debug-panel`, a page each | 19 / 22 ms | 52 % | 34 MB |
| 1600 new, light client | 20 / 27 ms | 147 % | 119 MB |
| 3000 new, light client | 41 / 55 ms | 162 % | 208 MB |
| 4000 new, light client | 55 / 75 ms | 165 % | 267 MB |
| 6000 new, light client | 4.2 s, one command in the 3 s | 174 % | 398 MB |
| 1600 of 0.0.5, light client | 20 / 22 ms | 62 % | 1158 MB |
| 2600 of 0.0.5, light client | 19 / 21 ms | 99 % | 1886 MB |
| 3200 of 0.0.5, light client | server ended by the 2 GB limit | | |

- The light client opens what a panel opens, one connection each, and throws the messages away: the new panel's `Follow` of all targets at 20 ms, or the 54 streams of
  0.0.5's panel. 0.0.5's panel does more than that (polls, a session's heartbeat), which is not in these numbers.
- **What runs out:** with the new panel the CPU, with 0.0.5's panel the memory, about 0.7 MB per panel.
- Clients that freeze (`SIGSTOP`; 500 new, 200 of 0.0.5): their connections were gone 20 to 26 s later, the server's memory did not grow and commands stayed at 20 ms.
- With 256 file descriptors the server logged "a client's connection could not be taken: Too many open files" and went on serving the clients it had.
- Not measured: a moving machine, which sends more readings, and the cycle on a real ring under this load.
- Measured on a build without the info log line per `Command` call and the server's own following of the logged targets.

## 2026-12-30, bench off/on and cable out again, with the process that ends at a late frame

The bench of a coupler and an EL2008 at 1 ms, the draft of 17:35 without PolyMX's lights, started again by a script whenever it ended.

| What was done | Control lost for | Set up again |
|---|---|---|
| Supply off and on, twice | 8.35 and 12.77 s | yes, control back about 1.3 s after the devices answered |
| Cable out and in, twice | 10.45 and 5.48 s | no, the ring was whole by itself |
| Supply off and on, and the cable out about 1 s later | 9.38 s | yes, about 1.2 s |

- The output was off after each and took commands at once. The process did not end in any of the five: no late frame came this time.
- A late frame was caused by pausing the process for 50 ms at a time: at the 9th pause it ended with SIGABRT, and the next one was in control 0.8 s later.
