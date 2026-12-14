# How the EtherCAT server takes on new devices: the options

Status 2026-12-14: options laid out, nothing chosen. This page is for the discussion in which a direction is picked.

## What the question is

The EtherCAT server is the program that talks to the machine's devices (drives, I/O terminals, the safety PLC, the
IO-Link master) many times per second. It is being split into a generic part, meant for every machine, and a part per
machine.

Inside the generic part sits a loop that every device of every machine passes through on every cycle. Today,
supporting a new device model means editing that loop and the code around it. That has three costs:

- **Risk to machines that already run.** An edit made for one device can break another.
- **Cost per change.** Each edit to the shared loop means a review of timing-critical code and a re-test on the rig,
  and an upgrade of a running machine has to be checked for faults the shared code might have picked up.
- **Collisions.** When two people work on two devices at once, their changes meet in the same files. On this machine
  that has caused real trouble.

The aim: a new device model is added without touching the shared loop, and the shared loop changes less and less
over time. This has to hold for the devices of the current machine and, as far as can be foreseen, for machines with
devices nobody can name yet.

Out of scope here: the same collisions also happened in the interface to the clients and in the operator panel. That
is a separate question for later.

## The options, in four groups

No option is best on every point. Each group below holds an option that is the best available on at least one.

### 1. Leave device support inside the shared code, and make changes safe instead of rare

Each machine is tied to the exact version of the shared code it was tested with, and a test kit with recordings of
real devices checks every change.

- For it: the least work, and it is the structure that already runs against simulated devices today.
- Against it: the shared code still changes with every device, and parallel work still collides. The safeguards
  (the version tie and the test kit) can be added to any of the other options as well.

### 2. A fixed interface that device code plugs into

The shared loop calls every device through one interface and knows nothing about any model. A device is a separate
unit of code that is added next to the loop, not in it. What makes the server safe to use (named signals, an answer
to every command, protection rules that always win) stays guaranteed by the shared part.

Three forms:

- **Open to other code bases from the start.** A machine can bring its own device support. Once others build on the
  interface it is expensive to change.
- **Kept internal first.** All device support stays in the generic code base, and the interface is opened up when a
  second machine needs it. It can still be corrected after real devices have shown what it lacks. This is the
  current leaning.
- **With the set of devices fixed when the server is built.** Mistakes in how a machine's devices are put together
  are found at build time, but every machine gets its own build, and a different set of devices means a new build.
  Changing the wiring on site still needs no build. Not tried out.

A trial version was built and run with simplified stand-ins for the five kinds of device on the current machine. It
worked. No real device has been moved onto it yet.

A more radical form was tried as well: a minimal loop that only moves bytes and fixes the order of calls. Its
innermost part is smaller, but the guarantees above then rest on agreements between device units, or on standard
units every machine runs, which are shared code again. As measured here it gains nothing over the interface above.

### 3. Describe devices as data instead of code

A device model is a description file; the shared part contains the machinery that reads it.

- For it: a simple device is added by writing a file, each fact about a device is written down once, and a
  description cannot contain a programming error that stalls the machine.
- Against it: the drives and the safety PLC behave in ways a description can't express, so the reading machinery in
  the shared part grows with every such kind of device. Not tried out.
- The simple-device part of this can be had under groups 1 and 2 as well.

### 4. Shield the rest of the machine from a faulty device unit

Device code runs under a restriction (a small language that can be checked beforehand, or partly on a separate
thread), so a programming error in one device can't stall the others.

- For it: the only options that prevent this by construction.
- Against it: the largest and most complex shared part. Prevention was called "nice if there is a cheap way"; tests
  and reviews are accepted as enough. Not tried out.

## What would happen with a very large device catalogue

Asked as a test: could all of Beckhoff's EtherCAT devices (about a thousand order numbers) be supported without the
shared part growing much?

- Most of the catalogue is simple I/O that a description covers. No change to the shared part in groups 2 and 3.
- About a dozen families (drives, encoders, measurement terminals, gateways) need code per family. In group 2 that
  code sits outside the shared part.
- A short, known list of bus features (precise time synchronisation, safety data passed between devices, firmware
  updates, devices that are plugged in while running, and a few more) has to be built into the shared part under
  every option. Each is built once. The current machine uses none of them.

So the shared part grows with the number of bus features, about a dozen, and not with the number of devices.

## What is not known yet

- Whether the real drivers fit the interface of group 2. The trial used simplified stand-ins. Moving one real drive
  onto it would answer this. That work has not been started and has no estimate yet.
- How much of the collision problem this solves. Many of the collisions were in the code that serves the clients.
  The split itself removes those for devices of a kind the clients already know; for a new kind they remain.
- What happens when a future device can do something for which the clients have no word yet. That is a separate open
  decision.
- Whether the two drive types can share their motion logic. Also a separate open decision.

## What helps to bring to the discussion

- Which devices are expected on future machines, and whether any needs the bus features listed above.
- What a re-test on the rig costs, and how often an upgrade of a running machine is acceptable.
- Whether anyone outside the EtherCAT team will write device support, and when.
- Whether it is really fine that every device's support lives in the generic code base, also for a device only one
  machine has.
