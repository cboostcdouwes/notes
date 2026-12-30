# Testing the new server on the PolyMX machine

The new server with its new gRPC interface and the debug panel, on the machine's PC, in place of 0.0.5 for the
length of the test. Nothing of 0.0.5 is changed or removed.

Stand where you can reach an emergency stop, keep the robot parked and the sled's travel clear.

## Put it on the machine's PC

On the development PC, in `polymx-machine/`:

```sh
deploy/pack.sh ~/polymx-split-test
scp -r ~/polymx-split-test <the machine's PC>:
```

On the machine's PC, in `polymx-split-test/`:

```sh
docker load --input image.tar.gz
docker compose run --rm --no-deps server polymx-server /app/machine.toml --check
```

`machine.toml` in that directory is the one the server reads. Limits can be changed there; a changed file is used
after `docker compose restart server`.

## Start

1. Stop the application, then 0.0.5's server and its panel, from the directory of its compose file:
   `docker compose --profile panel stop`. Two servers on one ring disturb each other's frames, and the application
   would command the new server through 0.0.5's interface, which it also offers.
2. `docker compose up -d`. Where the ring is not on the interface that `compose.yaml` names, put
   `ETHERCAT_INTERFACE=<interface>` in a file `.env` beside it first.
3. `docker compose logs --follow server`
4. Open `http://<IP address of the machine's PC>:8081`. Under a host name the page is refused, unless the panel's
   command in `compose.yaml` gets `--host-name <name>`.

A start that ends with "was changed and saved, and the drive was told to restart itself" is no fault: the sled's
drive had another pulse count for the laser scanner than `machine.toml`. Docker starts the server again; the
starts before the drive is back fail.

## What stops you if you do not know it

- **`Supervision` rejects every command** to the sled, the lights and most outputs until its heartbeat toggles. In
  the panel: ⟳ beside the switch of `Supervision.heartbeat`, at an interval well below the `quiet_ms` of
  `machine.toml`. It ends with the page or its connection. Then the axes stop and most outputs go off,
  `SafetyEthercatSafe` among them, so that a safety reset is needed. Leave that page open.
- **The safety circuit opens when `SafetyEthercatSafe` goes off,** and stays open until it is on and a safety reset
  was done. It is off after a start of the server.
- **`SledFlipperProtection` rejects moves of the sled** unless `FlipperAtUp` is on and `FlipperDown` is off. It
  rejects lowering the flipper while the sled moves, is not homed, or is in the stretch `partly_under`.
- **An axis needs `Enable`, then `Home`, before it moves.** The sled homes at the start of its travel, against the
  stopper, and then stands at 0, outside of the limits it is moved in: those keep it off both stoppers.
- **Moves run at the highest speed of `machine.toml` until told otherwise.** Set `Sled.move_speed`, and that of
  both lights, before the first move.

## Order

Go on only when a step is right.

1. **Nothing commanded.** The log tells that `bus.in_control` is true, and every warning in it is one you can
   explain, such as the open safety circuit. In the panel the inputs follow the machine: press a button, open the
   door, cover a distance sensor.
2. **One output:** `StartButtonLight`.
3. **The heartbeat,** then `SafetyEthercatSafe` and the safety reset, then the vacuum and release outputs.
4. **The safety circuit** opened and closed once with both drives enabled and everything at rest. No axis may move
   when it closes. The lights report a fault, which `ResetFault` clears.
5. **A light:** enable, home, a short slow move, `Stop` during a move. Then the other light, then `LightLift`.
6. **The sled:** a tenth of its highest speed or less. Enable, home, a short move, `Stop` during a move, a move
   to each end. `Hold` during a move, then `Resume`; another `MoveTo` while a move is under way. Then faster. If the drive refuses the first move after homing, or warns of its software limits, set
   `limits.position.min` of `[signal.Sled]` in `machine.toml` to 0: the drive then does not take a move from outside its limits.
7. **The flipper with the sled.** Measure the stretch in which the lowered flipper meets the carriage: move the
   sled slowly with the flipper up and read the position where the carriage begins to be under it. The values in
   `partly_under` are an estimate.
8. **The checks on the drives:** [section 6 of the review](../../../../split-architecture.review.md#6-to-check-on-the-machine)
   in the notes. Objects are read in the panel's Objects view.
9. **A drive's supply off and on** while the server runs, first a light's, then the sled's. The panel shows
   `bus.in_control` off, then on again; the axis has to be enabled and homed again.
10. **The heartbeat stopped during a slow move:** the axis stops.
11. **The server ended during a slow move:** `docker compose kill server`. The axis stops. Docker does not start a
    killed container again: `docker compose start server`.

## The log

Every command is in it with its outcome, a rejected one as a warning with the reason, and so is every change of an
axis's state, a safety block's state, an output or a condition. The panel's own tells which page had the heartbeat toggled and
why that stopped. Keep both before the containers are removed: `docker compose logs --timestamps server > server.log`, and
the same with `panel`.

For more about one device, by its position on the ring:
`RUST_LOG='info,[device{position=11}]=debug' docker compose up -d server`. This starts the server anew.

## The recording of the drives

Every start writes what the drivers of the sled and the lights get and send to a new file `drives-<time>.txt` in
`recordings/`, with a copy of `machine.toml` beside it. Nothing else reads it on the machine. Docker makes the
directory: one made by hand stops the start, because the server can't write in it. After the test:

```sh
gzip --keep --stdout recordings/drives-<time>.txt > drives.txt.gz
```

Take the files of `recordings/` along with the logs. A killed server loses the last tenth of a second. What to do
with them: `ethercat-bus-recorder/README.md`.

## Back to 0.0.5

1. `docker compose logs --timestamps server > server.log`, then `docker compose down`.
2. **Switch the supply of the sled's drive off and on.** The new server switches on the drive's own limits of the
   travel (0x2400). 0.0.5 never writes that setting, and it lasts until the drive loses its supply.
3. Start 0.0.5's server and the application as usual.
