# ethercat-driver-recorder

It goes once the axis driver is reviewed and tested on the machine.

For a change of the drives' drivers that can't be tried on the machine. `polymx-server-recording`
is `polymx-server` that, with `--record-in <directory>`, also writes every call the
drivers of the iX7NH and the ECOMODUL get and what they answer and send: the inputs, the commands
with the speed and the acceleration of a move, also those a function block gives, the set-ups of
the ring with every object read and written, and the outputs. How the image starts it:
`polymx-machine/deploy/compose.yaml`.

    cargo run --offline -p ethercat-driver-recorder -- replay drives-<time>.txt drives-<time>.toml out.txt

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
