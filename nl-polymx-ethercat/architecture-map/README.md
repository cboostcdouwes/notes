# Architecture map

A zoomable map of the split EtherCAT server: the system's parts as nested boxes, opened by zooming
in, down to the types and functions of the code, with the interfaces between the parts as ports on
the boxes. It checks the interfaces against the design document and against how the code uses them.

The map is built from three sources:

- **[model.toml](model.toml)**, written by hand: the parts, what code each holds, the interfaces,
  the rules, and the parts without code (planned, TODO, clients, hardware).
- **The code**: the workspace `model.toml` names, read through a SCIP index from rust-analyzer.
- **The design documents** `model.toml` names: their sections, tables and Rust blocks.

Why it is built this way: [DESIGN.md](DESIGN.md).

## Build

```sh
./build.py               # index the code, check, write out/
./build.py --help        # the other options
python3 -m unittest discover -s tests
```

Needs Python 3.11+, cargo, and rust-analyzer: `$RUST_ANALYZER`, else on `PATH`, else the one VS
Code's rust-analyzer extension ships. The index and rust-analyzer's build output go to
`~/.cache/architecture-map/`.

It writes `out/architecture-map.html`, one file that works offline, and `out/site/`, the same page as
separate files for publishing. The artifact is
https://claude.ai/artifact/2PGuKgFja5XLPF9BbqNbrQ (slug `0b354d36-f0df-43a8-b41f-51ea633a3a01`):
republish the files of `out/site/` to it. It prints the errors and warnings; `--strict` exits 1 on an error.

## When the architecture changes

| Change | Do |
|---|---|
| Code changed | `./build.py` |
| Design document changed | `./build.py` |
| A part, crate or module added, moved or renamed | its `[[node]]` in `model.toml` |
| An interface's items changed | its `[[interface]]` `items` |
| Interfaces settled for now | `./build.py --accept`; later builds list what changed since |

A `model` finding names an entry in `model.toml` that no longer matches the code or the documents;
`unclaimed-crate` names a crate no node holds.

## model.toml

The loader, [archmap/model.py](archmap/model.py), holds the allowed keys, kinds and statuses, and
rejects anything else, naming the entry to fix.

`[map]`: `title`; `workspace`, the Cargo workspace, relative to this file; `documents`, key → path
of each design document; `design`, the key of the one whose Rust blocks define the interfaces;
`allow_external`, crates an interface may name without an `interface-leak` finding.

`[[node]]`: one box.

- `id`, `name`, `kind`, `parent`.
- `code`: the code the node holds, `"crate"` or `"crate/module/path"`. The longest claim wins, so a
  part can hold a crate and a component one module of it.
- `status`: `planned` and `todo` are drawn dashed. Without it, a node is built when it holds code.
- `doc`: `"<document>#<heading>"`, a heading without its number. `row`: `"<document>#<heading>/<first
  cell>"`, the row of the parts table that describes it.
- `must_not_depend`: nodes whose code it must not use. `must_not_use_packages`: crates it must not
  use. Both are checked in the code and in Cargo.toml.
- `boundary`: whether uses across its edge are checked; the default is true for parts and crates.
- `packages`, `collect_externals`: where third-party crates are drawn.
- `role`: `wiring` for a crate that puts the parts together and so uses all of them (its arrows are
  faint); `tool` for development and test support (hidden unless View → Tools and demos).

`[[interface]]`: a port on its owner's box.

- `id`, `name`, `owner`.
- `items`: public paths, `crate::path::Item` or `crate::path::*`. An exact path takes an item from a
  `*`. `exclude` takes items out.
- `doc`: the sections that define it. `status`: `todo` or `planned` when it has no code yet.
- `consumers`: the nodes meant to use it, drawn while no code does.
- `shared`: types every side names, such as the values that cross the port. Uses of it are listed in
  the users' panels, not drawn as arrows, unless a rule forbids the use.

`[[flow]]`: a runtime flow between two nodes, `from`, `to`, `label`. In the runtime view the flows
place the boxes: in a box whose children have flows between them, the children stand in the flows'
order, and a child with no flow stands apart. Give a part a flow to put it in the chain.

## The page

- **Two views.** *Runtime* lays out and draws what moves while the server runs: the flows, and code
  uses only inside boxes no flow orders, such as a crate. *Dependencies* lays out and draws which
  code uses which, users above what they use. Each draws only the relation it is laid out by.
- **Zoom.** Scrolling into a box opens it; scrolling out closes boxes that have become small. Double
  click or the `+` opens and closes one. The depth buttons open the model level by level.
- **Arrows.** Every use of one item by another is lifted to the boxes that are open, one arrow per
  pair, coloured by the worst use in it (see the legend). A use that crosses an interface ends on its
  port once the owner is open. An arrow between boxes in the same box follows ELK's route; one across
  box borders is a curve.
- **Interfaces only** shows only the items interfaces expose, with every port.
- **Panel.** A box: its row of the parts table, the interfaces it offers and uses, its rules,
  findings and design section. An interface: each item against the design, member by member, its
  users and its findings. An item: its signature, documentation, members, what it uses and what uses
  it, its source. An arrow: the references it stands for.
- **Checks** lists the findings by rule; **Changes** the interface changes since the baseline.
- **Hide** a box with `hide` on its outline row, from its panel, or `h` when it is selected: it goes
  with everything in it and every arrow to or from it. The header shows how many are hidden and
  brings them back; searching for something hidden shows it again. The browser remembers them.
- Keys: `/` search, `f` fit, `i` interfaces only, `h` hide, `+` `-` zoom, `Enter` open the selected box,
  `Esc` clear the selection. A link to `#<node id>` opens on that node.

## Checks

The rules, their severity and what each checks are in `RULES` in
[archmap/analysis.py](archmap/analysis.py); the page's Checks tab lists them. The tests give each
rule a case in [tests/fixture](tests/fixture).

## Files

| Path | What |
|---|---|
| [build.py](build.py) | The command line: runs the steps below, writes `out/` |
| [archmap/scip.py](archmap/scip.py) | Reads the SCIP index (protobuf) and its symbol strings |
| [archmap/workspace.py](archmap/workspace.py) | `cargo metadata`, running rust-analyzer, stale files |
| [archmap/rustsrc.py](archmap/rustsrc.py) | Rust text without a parser: masking, brackets, impl blocks |
| [archmap/code.py](archmap/code.py) | Items, references and public paths from the index |
| [archmap/docs.py](archmap/docs.py) | Sections, tables and Rust blocks of the design documents |
| [archmap/model.py](archmap/model.py) | Loads and checks `model.toml` |
| [archmap/analysis.py](archmap/analysis.py) | Owners, interfaces, uses and the checks |
| [archmap/export.py](archmap/export.py) | The page's data; the interface baseline |
| [web/](web) | The page: `index.html`, `style.css`, `app.js` |
| [vendor/](vendor) | elkjs, the layout engine ([vendor/README.md](vendor/README.md)) |
| `interfaces.baseline.json` | Written by `--accept` |

## The data file

`out/site/data.json` (inlined in the single file) is written by
[archmap/export.py](archmap/export.py) `build_data` and read only by [web/app.js](web/app.js);
the field names are in those two places. Items are rows with one-letter keys, and references are
`[source item, target item or -1 - external index, kind, count, first line]`, to keep the file
small.
