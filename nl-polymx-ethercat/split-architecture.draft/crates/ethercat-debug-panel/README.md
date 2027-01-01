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
server, here PolyMX's built with the feature `simulated-ring`, which `--sim` needs; `--debug-objects` on it adds the panel's Objects view.
On the simulated PolyMX nothing confirms the flipper up, so the sled accepts no move until `SledFlipperProtection.bypass` is switched on in the page, which then shows `Sled.protection_bypassed` as raised.

- `--server HOST:PORT`: the machine's gRPC interface. It may be on another computer.
- `--listen IP:PORT`: what the page is served on. The default reaches this computer only.
  **The page has no login**: whoever reaches the address can command the machine.
- `--schematic FILE`: a drawing of the machine, see below.
- `--at-most-every-ms MS`: the least time between two readings of one target that a page starts
  with; the page can pick another.

The page and everything it loads are inside the program. It fetches nothing from another
computer, and the page's content policy lets only its own script run.

## What it shows

- **Always in view**: that the devices are simulated, where they are, the connection to the machine's server, whether this program may command
  (the server's answer to `Hello`), whether the server has control of the machine or why not, the levels
  and counts the machine keeps about its ring and cycle and the longest a period took (the
  cycle's other times are in the list), every raised condition, the targets the person pinned,
  every level that toggles by itself, and a log.
- **The log** has every command of this page with its outcome and, for a rejection, who rejected it
  and why. It also has what the machine did without this page: control of the machine lost or back, a
  condition raised or cleared, an axis in error, a safety block in another state, an output that was
  switched, what a function block states, and when readings arrived late. The server's own log has the
  commands of every client.
- **Schematic**: the machine's drawing with the readings laid over it, when one was given. It is
  then the first view and the one the page opens on. The button in its top left corner gives the
  drawing the whole window and takes everything else of the page away. A click on an output
  still switches it there; no other pick shows anything, and what was not carried out is said in
  a note over the drawing for a few seconds. The browser's own fullscreen is the browser's key.
- **Targets**: one widget per target, under the machine's display groups; without one, under its
  device, its function block, or "Virtual signals". A part (`part_of`) is folded under its
  whole, to any depth: a plain part is a line under it, a condition a chip, and a part that is
  an axis or has parts of its own is shut until opened, with its value and what is raised under
  it on its line. A group's count is its targets, parts included.
- **Ring**: every device at its place in the ring with its name and identity, the targets it
  carries with their values, and its raised conditions.
- **Objects**: read or write an object of a device's dictionary, when the server allows it.

The filter takes what is typed anywhere on the page, a digit picks the view at that place, `?`
lists the keys. `Esc` does one thing per press, the nearest first: it leaves the field being
typed in, clears the filter, gives the window back to the page, closes what is beside the view. "Active" leaves what is raised, moving, toggling or changed in the
last seconds. A click on a target in the Ring or the Schematic, or on a pinned target's name,
shows that target's widget beside the view, whichever view is shown. Where a function block
refused a command, its name in the rejection shows the block's signals there.

The ☆ beside a target's name pins it: it then sits above the views with its value, and a written
level with its switch and a ⟳ that starts and stops its toggling. The page keeps in the browser,
per machine name, what is pinned and which groups the person shut; the view is kept in the
address, so a reload or a link opens the same one.

The list beside the filter sets how often this page takes a target's reading: from the cycle's
period, below which nothing changes, to the interval at which the page reads every target
anyway. It holds for this page only and is kept in the browser per machine name.

An axis with travel limits moves by its travel bar: a click on the bar, or a press released
elsewhere on it, sends a move to that place, which is shown at the pointer while it is held;
`Esc` gives it up. The limit at each end of the bar is a button that moves the axis to that end.
A move sent during a move replaces it, as the machine has it for any move. A step is a move
to a position the page works out, since an axis need not accept a move by a distance: that far from
where the axis's move ends, or from where it stands where it has no such end.

**Together** collects commands instead of sending them: they are listed above the views in the order
they were made, and `Send … together` sends them as one group, all in one period or none. Some
signals need it, such as a move profile's `count`, which holds for the move it is sent with. A
stop is sent at once all the same. A group that is not applied stays collected.

A value no exchange ever carried reads "never read", not zero. A reading that stopped being
fresh is dimmed and marked "stale". Without the machine's server the page says so, keeps what
it last heard dimmed, and reconnects by itself; after a new start of the server it takes the
new description.

The page commands nothing by itself. The one exception is asked for: any written level can be
set to toggle at an interval (the ⟳ beside its switch), in place of a client the machine
expects, a heartbeat for one. The program does the toggling for the page that asked, and stops when
that page closes, its stream ends, the server goes away, or the page hangs: while something toggles
for it, a page says every second that it is there, and the toggling ends once it was silent for
`PanelOptions::there_within` (`src/routes.rs`), as when a phone is locked. A pinned level
does not start toggling again by itself. Why a toggling stopped is in the page's log and in the
program's.

## The schematic

An SVG file, drawn in any editor. An element shows a target by naming it:

| Attribute | On | Meaning |
|---|---|---|
| `data-target="<target>"` | any element | The element shows this target, and a click on it shows the target's widget beside the drawing. A click on a written level also switches it. Of elements drawn inside one another, the innermost takes the click. |
| `data-travel="<dx> <dy>"` | an element with `data-target` | Draw the element where it is at the lower end of the target's limits; it is moved by `dx`,`dy` (the drawing's units) at the upper end, and in proportion between. For an axis the position and the position limits are used; for a number or a measurement its value and its limits. Without limits the element stays. An axis's element is dragged along this line to move the axis: a copy shows where to, the move is given at the release, and `Esc` gives it up. |
| `data-unit="none"` | a `<text>` with `data-target` | Show the value without its unit. |

The whole of a named element takes the click, also where the drawing leaves it unfilled. A group
(`<g>`) names a target as any element does: the whole box around what is drawn in it then takes
the click, also between its shapes, and the fill or stroke the page sets reaches what in the group
has none of its own. So a symbol and its
label go in one group that names the target, and a click on the label is a click on the symbol.

What the page does with a named element, by the target's kind:

- A level: sets `data-level` to `on`, `off`, `raised` (a condition that is on) or `unknown`;
  `page/schematic.css` fills the element by it.
- A number or a measurement on a `<text>`: the text becomes the value with its unit, and of a code
  that has a name its name. On another element only `data-travel` applies.
- An axis, or a device's number whose codes have names, such as a safety block's state: sets
  `data-state` to the state's name; the stylesheet strokes the element by it. On a `<text>`, the
  text becomes the state, in its colour.
- Every kind: `data-fresh` is `stale` or `never` where the reading is; the element is dimmed.

A target the drawing names and the machine does not have is listed above the drawing, and its
element is dimmed.

The file ends up inside the page, so the program **refuses** at its start, with the reason, a
file that has a `script`, `foreignObject`, `iframe`, `embed` or `object` element, an `on…`
attribute, an `href` or `src` that leaves the file (anything but `#…` or `data:image/…`), or
a document type or entity declaration. Nothing is stripped: the file is served as it is or not
at all. The page drops the same elements and attributes again when it takes the drawing in.

### Examples

A drawing belongs to its machine and is kept with it. A small one to start from is
`crates/ethercat-stock-server/complete-example.svg`. The PolyMX machine's,
`crates/polymx-machine/polymx-schematic.svg`, uses every attribute above.

```
ethercat-debug-panel --server 127.0.0.1:50051 --schematic crates/polymx-machine/polymx-schematic.svg
```

## The page's interface to the program

The program passes the calls of the machine's gRPC interface on as they are, and knows none of
their messages: `POST /api/<Call>` is that call of `ethercat-grpc/proto/machine.proto`.

```
curl -H 'content-type: application/json' 127.0.0.1:8080/api/Command \
  -d '{"commands":[{"target":"Lamp","value":{"boolean":true}}]}'
```

The JSON is protobuf's own mapping, with the names of the proto file: an enum's value by its name, a
64-bit integer as text, since a page's numbers are exact up to 2^53 only, bytes as base64, and an
optional field that is not set left out. As in any message of the interface, a number a command
leaves out arrives as 0. `Follow` is answered with a line of JSON for each reading.

`src/routes.rs` lists the few requests that are the panel's own: the page's files, what the program
says about itself, the drawing, and the toggling.

What the page makes of the messages is in `page/messages.mjs`, and of numbers that are typed or pointed
at in `page/numbers.mjs`; both are without the DOM. Their tests are not part of `cargo test`:

```
node --test crates/ethercat-debug-panel/tests/
```

## What it cannot do

- It has no login and no encryption: keep `--listen` on this computer or a trusted network.
- It shows one machine per program.
- It records nothing: no trend of a value over time, and the page's log is gone with the page. A server records with
  `--record-in`, and the panel shows such a recording too: [`ethercat-recorder`](../ethercat-recorder/README.md).
- An axis's `MoveTo` direction (for a rotary axis) is in the interface and not on the page.
- A device's registers can be read and written with `/api/ReadRegister` and `/api/WriteRegister`; the page has
  objects only.
- It tells a condition from another virtual level by a rule of its own (a virtual read level
  with a device): the description does not say which a level is.
