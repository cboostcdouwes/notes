# ethercat-debug-panel

A debug panel for any machine on the generic server, as a web page. The program is a plain
client of the gRPC interface (`ethercat-grpc`): a machine's `main` needs nothing for it, and
the panel's code names no machine. Everything on the page comes from the machine's
description.

## Start

```
polymx-server machine.toml --sim --address 127.0.0.1:50051
ethercat-debug-panel --server 127.0.0.1:50051
```

Then open `http://127.0.0.1:8080`. `--help` lists the options. The first line is any machine's
server; `--debug-objects` on it adds the panel's Objects view.

- `--server HOST:PORT`: the machine's gRPC interface. It may be on another computer.
- `--listen IP:PORT`: what the page is served on. The default reaches this computer only.
  **The page has no login**: whoever reaches the address can command the machine.
- `--schematic FILE`: a drawing of the machine, see below.

The page and everything it loads are inside the program. It fetches nothing from another
computer, and the page's content policy lets only its own script run.

## What it shows

- **Always in view**: the connection to the machine's server, whether this program may command
  (the server's answer to `Hello`), the ring's exchange and what the machine tells about its ring
  and cycle, every raised condition, every level that toggles by itself, and a log of every
  command with its outcome and, for a rejection, who rejected it and why.
- **Targets**: one widget per target, under the machine's display groups; without one, under its
  device, its function block, or "Virtual signals". A part (`part_of`) is folded under its
  whole, to any depth: a plain part is a line under it, a condition a chip, and a part that is
  an axis or has parts of its own is shut until opened, with its value and what is raised under
  it on its line.
- **Ring**: every device at its place in the ring with its name and identity, the targets it
  carries with their values, and its raised conditions.
- **Schematic**: the machine's drawing with the readings laid over it, when one was given.
- **Objects**: read or write an object of a device's dictionary, when the server allows it.

The filter takes what is typed anywhere on the page; `Esc` clears it, `1` to `4` pick a view,
`?` lists the keys. "Active" leaves what is raised, moving, toggling or changed in the last
seconds. In the Ring and Schematic views a click shows that target's widget beside the view.

A value no exchange ever carried reads "never read", not zero. A reading that stopped being
fresh is dimmed and marked "stale". Without the machine's server the page says so, keeps what
it last heard dimmed, and reconnects by itself; after a new start of the server it takes the
new description.

The page commands nothing by itself. The one exception is asked for: any written level can be
set to toggle at an interval (the ⟳ beside its switch), in place of a client the machine
expects, a heartbeat for one. The program does the toggling for the page that asked and stops
when that page closes, its stream ends, or the server goes away.

## The schematic

An SVG file, drawn in any editor. An element shows a target by naming it:

| Attribute | On | Meaning |
|---|---|---|
| `data-target="<target>"` | any element | The element shows this target, and a click on it shows the target's widget. |
| `data-travel="<dx> <dy>"` | an element with `data-target` | Draw the element where it is at the lower end of the target's limits; it is moved by `dx`,`dy` (the drawing's units) at the upper end, and in proportion between. For an axis the position and the position limits are used; for a number or a measurement its value and its limits. Without limits the element stays. |
| `data-unit="none"` | a `<text>` with `data-target` | Show the value without its unit. |

What the page does with a named element, by the target's kind:

- A level: sets `data-level` to `on`, `off`, `raised` (a condition that is on) or `unknown`;
  `page/schematic.css` fills the element by it.
- A number or a measurement on a `<text>`: the text becomes the value with its unit. On another
  element only `data-travel` applies.
- An axis or a safety block: sets `data-state` to the state's name; the stylesheet strokes the
  element by it. On a `<text>`, the text becomes the state.
- Every kind: `data-fresh` is `stale` or `never` where the reading is; the element is dimmed.

A target the drawing names and the machine does not have is listed above the drawing, and its
element is dimmed.

The file ends up inside the page, so the program **refuses** at its start, with the reason, a
file that has a `script`, `foreignObject`, `iframe`, `embed` or `object` element, an `on…`
attribute, an `href` or `src` that leaves the file (anything but `#…` or `data:image/…`), or
a document type or entity declaration. Nothing is stripped: the file is served as it is or not
at all. The page drops the same elements and attributes again when it takes the drawing in.

### The example: the PolyMX machine

`examples/polymx-schematic.svg` shows the sled's rail from the side with the flipper and the
light lift, to one scale along the rail and upwards, and under it boxes of symbols for the
signals no source places on the machine. The file's header gives each length's source.

From a source:

- the sled's travel: the 0.0.5 `config/axis.toml`;
- the sled's length as drawn: the plate it carries (`nl-polymx-gazebo-spike/layout.py`); the
  carriage's own length is only assumed there and is not drawn;
- the flipper at the load end of the travel: its hinge's place along the rail and above the
  carriage, and its paddle's length, raised and lowered (`layout.py`). The raised outline shows
  `FlipperAtUp`, the lowered one `FlipperAtDown`;
- the lights' travel: `config/light-lift.toml`;
- the scan window along the travel: the QC application's release settings
  (`flexcompose.release.yaml`).

From the machine's owner (stated 2026-12-28), not from a file: the two light lifts stand at the
sides of the sled at the start of its travel, and each moves a bar light beside the plate up
and down. From the side the two coincide, so `Light1` and `Light2` are drawn end to end on one
lift, each moved by its own axis.

Assumed, as `layout.py` marks it: that the flipper turns about an axis across the lane.

Not to scale and not from a source: the sled's height, the bar lights' length and their height
over the sled, the symbols' sizes.

Not placed on the machine, because no source says where they are: the distance sensors, the
flipper's valves and vacuum, the robot gripper's signals, the vision lights, the pallet
sensors, the operator panel and the safety signals. They are the boxes under the rail.

```
ethercat-debug-panel --server 127.0.0.1:50051 --schematic crates/ethercat-debug-panel/examples/polymx-schematic.svg
```

## The page's interface to the program

JSON over HTTP; `src/routes.rs` lists the requests and `src/json.rs` the messages. A name of the
gRPC interface (a kind, a state, a reason) is spelled as the interface spells it, in lower case
without its enum's prefix.

- `GET /api/description`: the machine's description with, for every target, the whole it is
  folded under and its parts.
- `GET /api/readings`: server-sent events. One `Follow` call per page.
- `POST /api/commands`: `{"commands":[{"target":"Lamp","value":{"digital":true}}]}`, answered at
  the group's outcome: `applied`, `rejected`, `not_given` or `failed`, with `by`, `reason` and `why`.
- `POST /api/stand_in`: `{"page":1,"target":"Heartbeat","every_ms":100}`; 0 stops.
- `POST /api/object/read`, `/api/object/write`: `{"device":0,"index":24701,"subindex":2,"data":[1,0]}`.
- `GET /api/schematic`: the drawing.

## What it cannot do

- It has no login and no encryption: keep `--listen` on this computer or a trusted network.
- It shows one machine per program.
- It records nothing: no trend of a value over time, and the log is gone with the page.
- A group of several commands can be sent through the interface; the page gives one at a time.
- An axis's `MoveTo` direction (for a rotary axis) is in the interface and not on the page.
- It tells a condition from another virtual level by a rule of its own (a virtual read level
  with a device), and a safety block's state words are the panel's copy of the interface's
  comment: the description has neither.
