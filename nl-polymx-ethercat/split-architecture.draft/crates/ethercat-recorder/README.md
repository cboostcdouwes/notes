# ethercat-recorder

Records a machine while its server is in normal use, and plays the recording back. One file holds both sides of the
server, each line with its period of the cycle:

- **The ring**: what the server asks of the devices and what they answer, before a driver makes anything of it.
- **The clients' readings**: what the server makes of that, as the debug panel or any other client sees it.

Every server records with `--record-in`, in a new file per start:

    ethercat-stock-server machine.toml --interface enp1s0 --record-in recordings   # recordings/recording-<time>.txt.gz

The playback is a server of its own, for the debug panel or any other client:

    ethercat-playback recordings/recording-<time>.txt.gz --address 127.0.0.1:50060 --ring
    ethercat-debug-panel --server 127.0.0.1:50060

The panel then shows the machine with "(recording)" after its name, and a group "Replay":

- `Replay.playing`: switch it off to stand still. The recording plays once and stops at its last state; switched on
  there, it starts over.
- `Replay.position`: seconds from the start of the recording. Set it to jump.
- `Replay.speed`: how many times as fast as it was.

Every other command is refused, and so is every read or write of an object or a register.

With `--ring` it prints the lines of the ring as the playback passes them. At the start and after a jump it prints
`-- period <number>` and the last image of every device there. Standing still, that is what the ring held at the moment the
panel shows. `| grep ' 7 '` leaves the device at position 7.

## The file

Text, compressed with gzip while it is written: read it with `zcat` or `zgrep`, for one target `zgrep ' reads Lamp = '`.
One line per call, with the period of the last exchange before it, the ring position or `-` for the machine as a whole, and
the call:

    0 1 sdo-read 0x605a:00 -> Ok([05, 00])
    0 - op -> Ok(())
    1 - machine {"machine":"example", ...}
    7 1 outputs [06, 00]
    8 1 inputs [31, 06]
    8 - reads Axis.position = 12.5
    9 - exchange -> Err(NoResponse)
    14 - reads Axis.position = 12.5 carried-in 8

- `outputs` and `inputs` are there where they differ from the last ones. Outputs with the number 7 go out with the next
  exchange, and inputs with the number 8 came back in period 8.
- `exchange` is there where its outcome differs from the last one's. The first is taken as good.
- `machine` is the description clients get, as the JSON of the gRPC interface.
- `reads` is there for every change of every target, also one of a single cycle. Without more, an exchange carried the value in
  that period. `carried-in` names the last period that did, `never-carried` is a target without a reading,
  `no-measurement` a sensor that exchanges and measures nothing.
- `reached` says that what clients read is in the file up to this period.
- `left-out` tells how many lines were lost at least, because the file could not keep up. The playback says so too.

The lines of the ring and those of the clients are each in order; between the two, sort by the period.
A call that a client makes beside the cycle is among the others: its place by the period is approximate.

Not in it: the commands clients gave, their outcomes and the time of day, which are in the server's log.

A server that is killed leaves a file that reads up to its last 200 ms or so, after which `zcat` tells of an unexpected end.
One that did not get as far as serving clients leaves the lines of the ring, and nothing to play.

Every target is read every 100 ms for the age of its value. One that was fresh again without a change can read as
stale for so much longer, and an interruption that fell between two of those readings shows only in the ring's lines.

The simulated PolyMX machine takes about 6 MB per hour standing still and 11 MB per hour with the sled moving all the time. The
playback holds the whole recording in memory.

## For checking the simulated devices

A recording of the real ring and one of the simulated ring, from the same machine file, compare with `zdiff`; leave out the
clients' lines with `zgrep -v ' - reads '`. They differ in the text of a refused object (`Abort` or `Bus`), in identities
nothing reads, and in what a drive has saved.
