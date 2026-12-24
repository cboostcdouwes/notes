# Architecture map: design

## The problem

A map of the split server as designed in
[server-architecture.md](../server-architecture.md) and drafted in
[split-architecture.draft](../split-architecture.draft), in full detail:

- parts and crates as boxes that open by zooming, down to types and functions and their uses;
- the interfaces between parts visible as such;
- a check that the interfaces that are not implementation details are defined well enough for the
  implementation to follow from them;
- parts that are only planned (the bus, the client link) drawn too, dashed: a system diagram, not
  only a code diagram;
- easy to update as the architecture changes;
- kept in the notes and published as an artifact.

## What exists

| Tool | What it does | Why not |
|---|---|---|
| LikeC4 ([github](https://github.com/likec4), [npm](https://npmjs.com/package/likec4), [example](https://dev.to/aws-builders/stop-drawing-start-coding-modern-aws-architecture-with-likec4-31fc)) | Architecture as a DSL, a static site with drill-down views | Hand-written model only; no code, no interface checks |
| Structurizr ([site](https://www.structurizr.com), [site generator](https://www.github.com/avisi-cloud/structurizr-site-generatr)) | C4 model, views per level | Separate views per level, not zoom; no Rust code |
| cargo-modules ([docs](https://docs.rs/crate/cargo-modules/0.9.4)), cargo-arc ([README](https://docs.rs/crate/cargo-arc/0.2.1/source/README.md)), rust-analyzer's crate graph ([source](https://rust-lang.github.io/rust-analyzer/src/ide/view_crate_graph.rs.html)) | Rust crate and module graphs | Module level at best; no types, no use counts, no design ([forum](https://users.rust-lang.org/t/tool-for-analyzing-rust-module-and-type-structure/49858)) |
| ELK layered ([reference](https://eclipse.dev/elk/reference/algorithms/org-eclipse-elk-layered.html)), with ports and hierarchy ([React Flow](https://reactflow.dev/examples/layout/elkjs-multiple-handles), [JointJS](https://www.jointjs.com/demos/eclipse-kernel-layout)) | Layout of nested graphs with ports | A layout engine: used here |

None reads a Rust workspace down to its types and compares it with a design document, so the map is
built here, on a hand-written model for what has no code.

## Decisions

**Hand-written model plus extracted code.** `model.toml` holds what the code cannot say: the
parts, the planned ones, the rules from the design's "Does not know" column, which public items make
up each interface. Everything below the parts comes from the code and documents on every build, so
the only edits after an architecture change are where the model's claims moved.

**SCIP from rust-analyzer for the code.** `rust-analyzer scip` gives every definition and every
reference with its position, resolved through macros, re-exports and traits, in seconds. Rustdoc
JSON works on stable with `RUSTC_BOOTSTRAP=1` but has no references inside bodies, which the use
checks need. The protobuf is read by a small decoder ([archmap/scip.py](archmap/scip.py)), so the
build needs no Python packages.

**Rust text read without a parser.** Signatures as written, impl blocks and body positions come
from the source text, masked of comments and strings ([archmap/rustsrc.py](archmap/rustsrc.py)).
rust-analyzer's own signatures expand aliases and drop where clauses, which made the comparison with
the design report differences that were not there.

**The design document's Rust blocks are the interface definitions.** An interface item is designed
when a Rust block in one of its sections defines it; members are compared one by one, after
normalising whitespace, paths and where-clause bounds. `// Settled names:` marks names whose absence
is an error.

**SVG drawn by plain JavaScript, laid out by ELK in a worker.** SVG keeps text sharp at every zoom
and makes each box and arrow its own element for hit-testing and highlighting. Each open box is laid
out separately (`SEPARATE_CHILDREN`) with the arrows between its children lifted to them; arrows
across box borders are drawn as curves. Laying out the whole hierarchy at once
(`INCLUDE_CHILDREN`) routed every cross-border arrow through the boxes and stretched them into
mostly empty space. Faded arrows use `stroke-opacity`: `opacity` on 1500 arrows made Chrome paint
each into a buffer of its own and stalled the page.

**Runtime flows decide where the parts stand.** Code dependencies point from user to used, so
the front end and the realtime part, which both use the port crate, put the port below both. In a
box whose children have `[[flow]]`s between them, only the flows go to the layout, each turned
away from where data enters the box (a walk from the boxes that outside flows reach; a flow back to a
box on the walk's path is the way back). Code uses decide the order inside crates, where no flow
runs. A part with no flow is placed apart from the chain.

**Two views, not one drawing of both.** Flows and code uses between the same parts point in
opposite directions (port data flows from the front end through the port to the cycle thread; both
use the port crate), so drawn together they crossed everywhere. The runtime view draws flows and
leaves out the code uses between parts a flow places; the dependencies view draws only code uses,
laid out by them, which puts the port at the bottom.

**Not every use is a dependency worth an arrow.** Types every side names (`shared`, such as the
values crossing the port) are listed on the interface but not drawn between parts, unless a rule
forbids the use. The crate that wires the parts together (`role = "wiring"`) uses all of them, so
its arrows are faint until hovered or selected. Development tools and demos (`role = "tool"`) are
hidden unless asked for. The server's parts are grouped as a reader thinks of them: the client side
above the port, the cycle thread below it.

**Semantic zoom.** Zooming opens the box under the pointer once it fills a third of the view and
closes open boxes that have shrunk to a sixth, after the gesture ends; the relayout keeps the box at
the same place on the screen. Ports show only on open boxes (or in the interfaces view), so a closed
box takes all arrows on itself and the top levels stay readable.

**Two outputs.** One self-contained HTML file for offline use and the notes, and a site folder for
publishing as an artifact, where the worker must load from its own file.

**Stale index.** A source written after indexing has positions that point at other text: the
build indexes once more, and a file still changing is left out of the map with a finding.
