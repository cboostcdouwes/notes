# ethercat-recorder

Records a machine in two places, and plays both recordings back together:

- **At its gRPC interface**: what the server tells its clients. The debug panel or any other client shows it again.
- **At its ring**: what the server asks of the devices and what they answer, before a driver makes anything of it.

Both number what they hold by the period of the cycle. A server that runs with the first line below can be recorded with
the second at any time; the two files are of the same start of the server when they are to be played together.

    polymx-server machine.toml --interface enp1s0 --record-in recordings       # the ring, in recordings/ring-<time>.txt.gz
    ethercat-recorder record --server 127.0.0.1:50051 afternoon.rec            # the interface, until Ctrl-C or the server's end

    ethercat-recorder play afternoon.rec --address 127.0.0.1:50060 --ring recordings/ring-<time>.txt.gz
    ethercat-debug-panel --server 127.0.0.1:50060

The panel then shows the machine with "(recording)" after its name, and a group "Replay":

- `Replay.playing`: switch it off to stand still. The recording plays once and stops at its last state; switched on
  there, it starts over.
- `Replay.position`: seconds from the start of the recording. Set it to jump.
- `Replay.speed`: how many times as fast as it was.

Every other command is refused, and so is every read or write of an object or a register.

With `--ring`, `play` prints the lines of the ring as the playback passes them. At the start and after a jump it prints
`-- period <number>` and the last image of every device there. Standing still, that is what the ring held at the moment the
panel shows. `| grep ' 7 '` leaves the device at position 7.

## The recording of the interface

- The machine's description, and every change of every target, also one of a single cycle.
- How old a value was, for the panel's "stale". A client learns that only by asking, which the recorder does every 100 ms:
  a value that was fresh again without a change can read as stale for so much longer, and an interruption that fell
  between two of those readings is not there.
- Not the commands clients gave, their outcomes, the server's log, or objects and registers. Not the time of day.

The recorder is a client like any other. A server ends the readings of a client that does not keep up; the recording then
ends too, and `play` says why it ended. What a server that falls behind its own cycle leaves out, it tells only its log.
One of a recorder that was killed reads up to its last 100 ms or so.

The simulated PolyMX machine takes about 8 MB per hour standing still and 17 MB per hour with its axes moving all the
time. `play` holds the whole recording in memory, about 0.15 GB for that last hour.

## The recording of the ring

The server writes a new file at every start, on a real ring and on a simulated one. It also serves to check the simulated
devices with; keep the machine file with it.

One line per call, with the period of the last exchange before it, the ring position or `-` for the whole ring, and the call:

    0 1 sdo-read 0x605a:00 -> Ok([05, 00])
    0 - op -> Ok(())
    7 1 outputs [06, 00]
    8 1 inputs [31, 06]
    9 - exchange -> Err(NoResponse)

- `outputs` and `inputs` are there where they differ from the last ones. Outputs with the number 7 go out with the next
  exchange, and inputs with the number 8 came back in period 8.
- `exchange` is there where its outcome differs from the last one's. The first is taken as good.
- `boot-id` names the server's start, by which `play` refuses a recording of another one.
- `left-out` tells how many lines were lost because the file could not keep up.
- A call that a client makes beside the cycle is among the others: its place by the period is approximate.

The file is compressed with gzip while it is written: read it with `zcat` or `zgrep`. One of a server that was killed
reads up to its last 100 ms, after which `zcat` tells of an unexpected end.

Two recordings of a start compare with `zdiff`. A real ring differs from a simulated one in the text of a refused object
(`Abort` or `Bus`), in identities nothing reads, in the `boot-id`, and in what a drive has saved.
