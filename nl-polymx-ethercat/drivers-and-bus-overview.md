# Drivers and the bus of the split EtherCAT server

For someone who writes or changes a driver. Read sections 1 to 4 of [architecture-overview.md](architecture-overview.md)
first; its marks and its way of naming sources hold here too. Names in italics are sections of `server-architecture.md`.

## Drivers

*The device interface* settles how a driver is written and added. The cycle knows no
device model: what a device's bytes mean is known only to its driver.

- A **device family** is a crate with a factory for its models, the drivers and their simulated devices (the
  draft's `ethercat-devices-*` crates). It knows its hardware and nothing of signal names or the machine.
- The **factory** checks a device's configuration before the bus is touched. It declares one target per
  signal wired to the device, and returns the driver.
- A **driver** implements the `Device` trait. One thread at a time has it: the one that sets the
  ring up, then the cycle thread. So it holds its state without
  locks:

  | When | What the driver does |
  |---|---|
  | Before the bus is touched | Gets what the machine states about each target, and answers what the device can do itself |
  | During every set-up of the ring, at the start or later | Sets its device up over SDO. It may block here, and only here |
  | Every cycle | Decodes input bytes to readings, applies commands, encodes output bytes |

- **What the machine states must meet what the drive can do.** A rotary axis, a reference kept without power,
  the features in use: where the drive cannot do it, the start reports it.
- **A driver begins anew with every set-up of the ring.** The set-up works with a copy of the device as the
  configuration left it (`Device: Clone`), so a driver has nothing to reset.
- **A driver gets whole numbers in the drive's units** (`DriveCommand` for an axis): the conversion has done the
  rounding.
- **SDO while the cycle runs.** A driver asks without waiting, the mailbox thread carries the transfer out,
  and the answer comes in step 2 of a later period. That path is the orange one in the port diagram.
- **Adding a driver changes no code of the generic server.**

## The bus

**The bus** (*The bus*) is one interface with two implementations: the real ring through EtherCrab, and a
simulated ring. Nothing outside the real implementation names an EtherCrab type.

- A set-up of the ring is a fixed order: discover the ring (PRE-OP), let the devices configure themselves over SDO, lay
  out the process image from what they declare, then SAFE-OP and OP. During it, SDO access may block.
- The bus states how many devices and how many bytes of process data it carries, and the start refuses a
  ring that needs more.
- Each period has one exchange for the whole ring, and it must not allocate. An exchange counts as failed unless
  every device took part, which the frame's working counter tells.
- After a cable was out the ring exchanges again by itself. An output then has its last commanded level, or its start
  value where the outage lasted long enough to lose control (*When control is lost*). After a
  device lost its supply the mailbox thread sets the ring up again, with the bus handed over by the cycle.
- The real ring has a thread of its own that sends and receives, with a helper thread of EtherCrab's. Where the
  machine asks for a realtime priority, the start refuses to run unless the helper has it too.
- While the cycle runs, SDO goes through a separate mailbox handle, used by the mailbox thread and never by
  the cycle thread.
- Distributed clocks are postponed. Adding them changes only the bus and the cycle's wait.

## Upkeep

Kept current with `architecture-overview.md`, whose end has the date of the last check.
