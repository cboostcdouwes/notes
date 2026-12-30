# PolyMX: what the machine file and the description do not tell

The targets, their units, limits and function blocks are in the output of `polymx-server <machine file> --describe`.

## Where things are

- The travel of the sled runs from its start (position 0, where it homes) to its end.
- The flipper is at the end of the travel. Lowered, it lies straight on the middle of the sled's carriage when
  the sled is at the end. The carriage is about 70 cm long.
- The two light lifts (`Light1`, `Light2`) are at the sides of the sled, at the start of the travel.
- The top lights are about a metre above the lifts and aimed at the middle of the plate. They are the same bar
  lights as those on the lifts.
- The barcode laser is slightly behind the flipper's joint, on the side of the start of the travel.
- The operator panel and the electrical cabinet are at one side of the rail. `polymx-schematic.svg` is seen from
  that side, with the start of the travel at the right.

## What things are for

- The lifts move the bar lights beside the plate up and down, to rake the light across the plate's face and to
  adjust for the plate's thickness.

## Wiring that software depends on

- The laser scanner is wired to the encoder output of the sled's drive. `encoder_output_pulses` of that drive is
  the scanner's setting; the sled's own moves do not depend on it.
