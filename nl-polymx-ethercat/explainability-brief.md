# Brief: keeping the split server's architecture explainable

For the architecture coordinator. It proposes a standing role: one session that keeps the design of the split
EtherCAT server easy to understand while the design changes. Nothing here changes the design itself.

## The problem

The design is hard to pick up again, even for its author after a weekend away. A newcomer would have a harder
time still.

Measured on 2026-12-21 on [server-architecture.md](server-architecture.md):
- About 1.5 to 2 hours of careful reading, with the working notes in
  [server-architecture.unsettled.md](server-architecture.unsettled.md) adding as much again.
- The document records decisions well but does not rebuild the picture in a reader's head:
  - It was written as a difference from 0.0.5, so a reader who never saw 0.0.5 has nothing to compare against.
  - The behaviour (one cycle, the port) came after the details that only make sense once you know it. This is
    fixed: those two sections now come right after *Terms*.
  - Sections explain by interface code with provisional names, so a reader has to learn names before knowing
    what they are for.
  - Open parts are TODO headings in the middle of the text.

## The role

One session, called in after each design change and on request. It works in three ways.

1. **It looks for the model behind each part and behaviour.** That is one sentence that predicts the details. For
   example: "the cycle thread owns everything below the port and takes no lock; everything above it sends commands
   in and reads published state". Each sentence is checked against the design and the code before it goes in.
2. **It proposes abstractions.** A part with no such sentence may be more complex than it needs to be. The session
   then proposes a simpler abstraction, with what it would cost, as a proposal for the design's owner. It never
   edits the design to fit the proposal.
3. **It keeps the explaining material in step with the design:**
   - the order of the design document and a one-page "how it behaves" section;
   - [architecture-overview.md](architecture-overview.md): the whole architecture, the front end included, for a
     reader who knows 0.0.5, in about half an hour (asked by the user 2026-12-21);
   - the slide deck: https://claude.ai/artifact/ENh8jY8mfjtHj2YxsY99Pj
   - the architecture map: https://claude.ai/artifact/2PGuKgFja5XLPF9BbqNbrQ
     ([architecture-map/README.md](architecture-map/README.md) says how to rebuild it).

## What it may and may not change

| May | May not |
|---|---|
| The order of sections, the wording around the design, summaries, diagrams, the deck and the map | Change what the design decides, the interfaces, or names a code block lists as settled |
| Propose an abstraction, a rename or a split, with its cost, including for settled parts and names | Apply that proposal without the design owner's yes |
| Add to `TODO.md` | Edit `decisions.md` (only on explicit request) |

"Settled" marks what work may build on, so that progress does not wait on open questions. It does not put a
part beyond change: a proposal to change one is welcome when it improves the architecture as a whole. Such a
proposal names what already builds on the settled part, since that is what the change costs.

The rules in `~/.claude/CLAUDE.md` apply as in any session, in particular: one source per fact, and docs name
their source rather than copying a value.

## Proposed first steps

1. A one-page "how it behaves" section in the design document, following a command from a client to a device and
   back, in the order the slide deck uses.
2. Interface code out of the running text, into an appendix the sections link to.
3. One-sentence models for the parts that do not have one yet. The first candidates are the port, function
   blocks against guards, and the machine's crate against the generic server. Abstraction proposals where no
   sentence holds.
4. A newcomer check after each change: a fresh session with no context reads the document for a fixed time and
   explains the cycle, the port and the path of a command. What it gets wrong shows what to fix next.

## Answered (2026-12-21, by the user through the coordinator)

- An abstraction proposal is approved by both the coordinator session and the user.
- The role is called in when a design is proposed, about once an hour at most.
- Proposed designs in the unsettled working notes are in scope at those points (the coordinator's reading of
  the user's "see 2").
