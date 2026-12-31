# ethercat-bus-recorder

A recording of the ring while a server is in normal use, to check the simulated devices with. A server started with
`--record-in <directory>` writes a new file `ring-<time>.txt.gz` there at every start, on a real ring and on a simulated one.
Keep the machine file with it.

One line per call, with the number of exchanges before it, the ring position or `-` for the whole ring, and the call:

    0 1 sdo-read 0x605a:00 -> Ok([05, 00])
    0 - op -> Ok(())
    7 1 outputs [06, 00]
    8 1 inputs [31, 06]
    9 - exchange -> Err(NoResponse)

- `outputs` and `inputs` are there where they differ from the last ones. Outputs with the number 7 go out with the 8th
  exchange, and inputs with the number 8 came back with it.
- `exchange` is there where its outcome differs from the last one's. The first is taken as good.
- `left-out` tells how many lines were lost because the file could not keep up.
- A call that a client makes beside the cycle is among the others: its place by the exchange is approximate.

The file is compressed with gzip while it is written: read it with `zcat` or `zgrep`. One of a server that was killed
reads up to its last 100 ms, after which `zcat` tells of an unexpected end.

Two recordings of a start compare with `zdiff`. A real ring differs from a simulated one in the text of a refused object
(`Abort` or `Bus`), in identities nothing reads, and in what a drive has saved.
