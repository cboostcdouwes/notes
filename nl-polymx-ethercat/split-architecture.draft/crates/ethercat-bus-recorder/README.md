# ethercat-bus-recorder

A one-off check of the simulated devices against the real ring. The simulated devices were written
from manuals. This tool records what the realtime part asks of a ring while it starts the PolyMX
machine, and what the ring answers: once on the simulated ring, once on the real one. It then
compares the two recordings.

It also records the two drives' drivers while the machine is used, to compare another version of
them with: see [the last section](#record-the-drives-in-use-and-replay-it).

It is not part of the server. Nothing depends on it, and its only hook into the realtime part is
the `Bus` trait: `Recording<B>` wraps a bus, passes every call on and keeps the call with its
answer. Never run on hardware so far: the real-ring path compiles, no more.

## Build and test

    export CARGO_TARGET_DIR=<a directory outside the notes>
    export CARGO_BUILD_BUILD_DIR=$CARGO_TARGET_DIR
    cargo test --offline -p ethercat-bus-recorder --no-default-features
    cargo build --offline --release -p ethercat-bus-recorder

The default feature `ethercrab` is what `record --interface` needs.

A static binary for the machine's PC is `--target x86_64-unknown-linux-musl` on the last command.

## Record on the simulated ring

`<config>` is the `config` directory of the production server's repository.

    cargo run --offline -p ethercat-bus-recorder -- record --sim --out sim.txt \
        <config>/machine.toml <config>/axis.toml <config>/light-lift.toml

Without `--until` the start is ended in PRE-OP, as on the rig. `--until op --periods <n>` lets the
start through and records the first `n` exchanges.

## Record on the rig

1. Stop the production server. The tool is a second master: its discovery takes every device back
   to INIT and then to PRE-OP.
2. Keep the safety tripped.
3. As a user that may open a raw socket, on the interface the production server is started with
   (`--interface` in its `docker-compose.yml`), with the three files the server runs with:

       ./ethercat-bus-recorder record --interface <interface> --out rig.txt \
           machine.toml axis.toml light-lift.toml

4. The expected end is the line `rig.txt: <n> records, the start was ended in PRE-OP` and exit
   code 0. Any other end says why on stderr and exits non-zero; what was recorded until then is
   still written.
5. Start the production server again.

Ended in PRE-OP, the ring never gets to SAFE-OP or OP and no output is driven: the wrapper refuses
the process-data mapping and both state changes without calling the bus.

PRE-OP is not read-only. Every device's driver makes its start-up writes: PDO mapping and
assignment, drive parameters, and on the iX7NH the parameters its profile marks `persist`, which
the drive saves when their value differs.

## Compare

    ethercat-bus-recorder compare sim.txt rig.txt

Exit code 0 when there is no difference, non-zero otherwise (the codes: `src/main.rs`). Record
both with the same `--until` and `--periods`; what one recording lacks is a difference.

## Reading a recording

One record per line, in the order of the calls:

    <ring position, or - for the whole ring> <call> [<bytes written>] -> <answer>

    11 identity -> name="iX7NH - Standard EtherCAT drive" vendor=0x00000000 product=0x00000000 revision=0x00000000
    10 sdo-read 0x605a:00 -> ok 0500
    11 sdo-write 0x6099:01 20a10700 -> abort 0x06010002
    11 register-write 0x0816 01 -> ok
    - map-process-data -> ok
    9 image-sizes -> in=28 out=3
    11 outputs -> 0600000000000000000060526c0e60526c0e01
    - exchange -> ok
    11 inputs -> 31060000000001000000000000000000000000

Bytes are hex in the order they travel, so a little-endian value reads reversed. An object is
`index:subindex`. `-` is an image or an answer of no bytes. The calls and answers are named in
`src/record.rs`.

An `outputs` line is the image staged for the `exchange` below it; an `inputs` line is the image
read after the `exchange` above it. The first exchange has no `outputs`: nothing was staged yet.

## Reading a comparison

The images are shortened here.

    position 11 (iX7NH - Standard EtherCAT drive): sdo-read 0x2422:00
      a: -> ok 10270000
      b: -> ok 00040000
    position 11 (iX7NH - Standard EtherCAT drive): sdo-write 0x240e:00, only in a
      a: 0100 -> ok
    position 11 (iX7NH - Standard EtherCAT drive): order of the distinct input images
      a: 5006... 3106... 3306... 3706...
      b: 5006... 2106... 3306... 3706...
    3 difference(s)

- The device's name is the one its recording's discovery gives; both when they differ.
- `a:` and `b:` show what follows the call on each recording's line.
- `only in a`: `b` doesn't make this call at this point of the start. The calls after it are
  still paired, so one missing call is one difference.
- The calls outside the exchanges must be the same, in the same order, with the same bytes and
  answers.
- The exchanges are compared coarsely, and the output says so: per ring position only the order of
  its distinct input images. In which exchange an image came, the output images and the
  exchanges' answers are not compared. An input that changes on its own on the real ring, such as
  a distance, differs every time.

Differences between the simulated and the real ring that the code as it is makes certain:

- A refused object is `abort <code>` on the simulated ring and `bus "<text>"` on the real one:
  `EthercrabBus` turns every mailbox error into text.
- Some simulated devices have zeros for the vendor, product or revision nothing reads.
- The simulated iX7NH starts with factory values, the real one with what an earlier start saved,
  so the reads of its `persist` parameters differ and the writes that follow are `only in` the
  simulated recording.

## Limits

- Only the PolyMX machine of `polymx-machine`, from the production server's three files.
- Ended in PRE-OP, a recording lacks what the start does later: the process-data mapping, the
  image sizes, the iX7NH's register writes before SAFE-OP, and the EL6224's port configuration in
  OP.
- `--until op` on the real ring is a real start: the ring goes to OP and the cycle runs the
  drivers. In the simulated recording the iX7NH's control word goes to operation enabled without
  any command. The cycle thread has no realtime priority, and when the tool stops the ring is left
  in OP without a master.
- No time is recorded.
- The tool reads nothing through the bus's mailbox; the wrapper would record such reads.
- When the ring reaches OP the wrapper asks the wrapped bus for every device's image sizes
  itself. Those are the only calls it adds.

## Record the drives in use, and replay it

For a change of the drives' drivers that can't be tried on the machine. `polymx-server-recording`
is `polymx-server` with one argument more, `--record-in <directory>`. It writes every call the
drivers of the iX7NH and the ECOMODUL get and what they answer and send: the inputs, the commands
with the speed and the acceleration of a move, also those a function block gives, the set-ups of
the ring with every object read and written, and the outputs. How the image starts it:
`polymx-machine/deploy/compose.yaml`.

    cargo run --offline -p ethercat-bus-recorder -- replay drives-<time>.txt drives-<time>.toml out.txt

gives the recorded calls to the drivers of the workspace it is built in, without a ring, and
reports every answer and every output image that differs. `out.txt` is the recording as these
drivers would have made it. Exit code 0 when nothing differs.

1. First with the drivers the recording was made with. It must report no difference: that shows
   that the recording and the replay are whole.
2. Then with the changed drivers.

What a replay can't show: the drive's answers are the recorded ones whatever the driver sends.
After a difference that would have changed what the drive does, the rest tells nothing. Give it
the build of the drivers with the same machine file; a file that states other limits makes other
calls.

One line per call: the driver as `<model>#<n>`, the call, what it was given, and after `->` what
came of it. The calls are named in `src/driver_calls.rs`.
