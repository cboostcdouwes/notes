# Realtime limits and PC setup

For when realtime behaviour of the EtherCAT server becomes important: what limits the cycle, what
limits motion control, and how to set up an industrial PC for it. Collected 2026-12-21 and
2026-12-22 from bench measurements on this development PC and a web search. Nothing here has been
tried on an industrial PC.

Measurements this rests on: `split-architecture.draft/crates/polymx-demos/RESULTS.md` (bench, from
2026-12-17) and `old/ring-loopback.spike/RESULTS.md` (rig).

## What one cycle waits for

An exchange crosses several threads and cores: the cycle thread hands the frame to the TX/RX
thread, the card's interrupt and the kernel's receive work run on the interrupt's core, that wakes
the TX/RX thread, which wakes the cycle thread. Every part that is not realtime, or has to wake a
sleeping core, adds to the worst case.

Found on the bench, in order of size:

1. **The TX/RX thread under the normal scheduler** waited behind any other program on its core,
   for milliseconds. Fixed in the draft: `EthercrabBus::open` takes the cycle thread's priority
   (`crates/ethercat-realtime/src/bus/ethercrab.rs`, `runtime/priority.rs`).
2. **Cores waking from deep idle states.** Blocking them (`/dev/cpu_dma_latency` held at 0, as
   root) took the idle PC to what busy cores gave.
3. **Wake-ups across cores.** Pinning the cycle and TX/RX threads to the interrupt's core helped
   with busy cores, not with idle ones.
4. **A rest of single exchanges up to a few hundred µs** on the standard kernel, also without the
   card. Where in the kernel was not traced.

Interrupt moderation on the card adds a fixed delay to every exchange: `rx-usecs` on the rig's
`igb`, software coalescing on this PC's `r8169`. Both have to be off and set at every boot.

## The shortest cycle

The limit is one exchange's round trip plus the operating system's worst-case delay plus the
cycle's own work. Published figures for the worst-case delay with `PREEMPT_RT` and a reserved
core: a few µs (IgH master at 1 ms, pinned), about 22 µs under heavy load (acontis), about 50 µs
as a rule of thumb. No source found reports a Linux EtherCAT master below 250 µs.

Estimate, not measured: 100 to 250 µs with the kernel's normal network path; around 50 µs may be
reachable with a TX/RX thread that polls constantly on a reserved core (EtherCrab's
`tx_rx_task_blocking` has a `spinloop` option; EtherCrab also has an XDP path). Neither tested.

The machine will not run below 1 ms (the user, 2026-12-22). There a good setup buys a guaranteed
bound on the worst case, not a shorter period.

## Limits for motion control

- **Position loops close in the drive.** In cyclic synchronous position mode the drive runs its
  current, speed and position loops itself, typically every 16 to 125 µs, and interpolates between
  the targets the master sends. The master's cycle sets how often the path gets a new point, not
  how stiff an axis is.
- **Path error from the cycle time**, with straight lines between targets: chord error
  e = v²·T²/(8·R) for speed v, cycle T and curve radius R. Drives that also take speed and
  acceleration, or interpolate with splines, reduce it.
- **Synchronising axes matters more than a short cycle.** With distributed clocks every drive
  applies its target at the same hardware-timed event (SYNC0), well under 1 µs apart, and the
  master's jitter only has to stay inside the margin before that event. Without them each axis
  applies its target when the frame passes, plus the master's jitter. Distributed clocks are
  postponed in the design (`server-architecture.md`, *The bus*); EtherCrab has
  `configure_dc_sync` and `tx_rx_dc` (`other-drives-against-the-interface.notes.md`).
- **A reaction in the master** takes one to two cycles plus the terminals' own delays. A digital
  input terminal's filter can be longer than any cycle (the EL1008's is milliseconds); fast inputs
  need terminals with short filters or timestamps.

## Setting up an industrial PC

- **Network card:** an Intel card used only for EtherCAT (i210, i226 or similar), interrupt
  moderation off, set at every boot.
- **Kernel:** `PREEMPT_RT` (mainline since Linux 6.12). One core reserved: `isolcpus`, `nohz_full`,
  `rcu_nocbs`, and `irqaffinity` keeping other interrupts off it. The card's interrupt on that
  core. With `PREEMPT_RT` the card's interrupt runs as a thread whose priority has to be set
  deliberately, or every exchange waits for it.
- **BIOS:** deep idle states off, fixed clock speed, hyper-threading off on the reserved core.
  Prefer a vendor that states realtime suitability: firmware interrupts (SMIs) can't be fixed from
  Linux.
- **The server:** the cycle and TX/RX threads both on the reserved core. The draft pins only the
  cycle thread today (`RealtimeConfig::core`). Holding `/dev/cpu_dma_latency` from the server is
  an option where the BIOS can't switch idle states off.
- **Acceptance:** `cyclictest` with OSADL's QA Farm options for hours under load, then a bench run
  at the machine's period.

## In a Docker container

Works: a container shares the host's kernel, so the realtime kernel, the reserved core and the
card's settings apply to it; they are set on the host. The loopback spike measured the same in
Docker as on the host. The container needs:

- `--network host`, or the interface moved into its network namespace, for the raw socket;
- `--cap-add SYS_NICE` and `--ulimit rtprio=99` for `SCHED_FIFO`;
- `--ulimit memlock=-1` for `mlockall`;
- `--cpuset-cpus` including the reserved core.

On the rig the loopback spike ran under `SCHED_FIFO` 80 in a container started with
`--privileged --network host`. Its earlier "Function not implemented" was musl's
`sched_setscheduler`, a stub; a static musl build has to use `pthread_setschedparam`, as the
spike and the draft do. A container with only the capabilities above, not `--privileged`, has
not been tried.

## Sources

- OSADL, *Configuration of the Linux PREEMPT_RT kernel*, COOL 2023:
  https://www.osadl.org/fileadmin/dam/presentations/COOL-03-2023/COOL-2023-03_Configuration-of-the-Linux-PREEMPT_RT-Kernel_Alexander-Baehr.pdf
- OSADL QA Farm, latency optimization:
  https://www.osadl.org/Real-time-optimization.qa-farm-latency-optimization+M53f0ce192ef.0.html
- acontis, *Running EtherCAT in real time on Linux*:
  https://www.acontis.com/en/running-ethercat-in-real-time-on-linux.html
- acontis, *Ubuntu 22.04 for real-time EtherCAT*: https://www.acontis.com/en/ubuntu-linux-realtime-howto.html
- Forlinx, *Preempt-RT and IgH EtherCAT master*:
  https://www.forlinx.net/industrial-news/igh-ethercat-preempt-rt-forlinx-ok3576-776.html
- SOEM issue 330: https://github.com/OpenEtherCATsociety/SOEM/issues/330
- Qualcomm, *RT validation and known limitations*:
  https://dragonwingdocs.qualcomm.com/System/Kernel/rt-validation-and-known-limitations
