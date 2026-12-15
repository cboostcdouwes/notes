# Fundamental questions under the split design

Started 2026-12-15 at the user's request: "start a list of the fundamental questions, I will choose the ones to
focus on." A question is here when several later choices hang on it. Each entry names where it stands and where
that is recorded; the sources hold the content. Nothing here decides anything.

Status words: *settled* (a recorded decision of the user), *assumed* (picked by Claude or carried over, not
confirmed), *open* (asked or noted, no answer), *contested* (a recorded decision that later statements go
against).

Files: "proposal" is `ethercat-server-split-architecture-proposal.md`, "log" is `device-support-growth.md`,
"generic split" is `generic-polymx-split.md`, "layer note" is `composition-layer.md`.

## Responsibility and protection

1. **What does the server do on its own when nobody supervises it?**
   - Stands: *contested*. The proposal's GA1 says nothing (a "won't", verified 2026-11-09). Against it: 0.0.5's
     leases, fallback and health output; the generic split's assumption A1 that those contracts carry over; a
     reversal of GA1 noted as pending since the review of 2026-11-11 (`TODO.md`); the user's supposition of
     2026-12-15 that a stalled non-realtime part should trigger the fallback (log, open question 15).
   - Hangs on it: fallback values and the safe stop (the proposal's safety gaps), sessions and ownership of
     outputs, what a held guard does when its holder never returns, stall detection through the layers.

2. **Where is the line between the server's protection and the safety hardware?**
   - Stands: *open*, stated nowhere as a decision. 0.0.5 tells the safety logic through one output
     (`SafetyEthercatSafe`); the proposal relies on device watchdogs when the process dies (*Failure handling*).
   - Hangs on it: what a protection rule may be relied on for, whether the server keeps a signal to the safety
     logic, the panic policy, question 1.

3. **What is a guard?**
   - Stands: *settled* that guards run in the server within one period and that a machine supplies them
     (generic split M2, M3; proposal R5). *Open* how they are expressed: code in the machine's crate (the user's
     "lambdas defined in the machine implementation"; G1 in the generic split, to review), kinds configured in
     the machine file (the prototype), or both. The user's position of 2026-12-15, as reported by the interlock
     chat: what a guard refuses is the guard's own logic.
   - Hangs on it: what a rule may read and do per kind of target (log, misfit 6), a guard's own events (log,
     open question 14), client-held guards, precedence between rules (proposal, open question 13), question 10.

4. **Who may command, and does anything own an output?**
   - Stands: *settled* that several clients command and only the rules limit them (proposal Q7, 2026-11-12);
     identity is cooperative, reads are open to all. 0.0.5 has sessions with ownership.
   - Hangs on it: the holder of a held guard, question 1 (whose supervision was lost), access control and the
     choice of socket (proposal, open question 1), ownership under a layer target (layer note).

## The interface

5. **Is the vocabulary clients see closed?**
   - Stands: *settled* as closed kinds (`capability-set-options.md`, 2026-11-11), with a known gap: what a
     capability outside the kinds changes is unanswered (log D7, "Can't say yet"). The alternative of flat
     points with a schema is add-on S3 in the log.
   - Hangs on it: every device family of this machine needed an edit of the port (log, *The spike*, D7), so no
     design reaches "no shared edit for a new device" (log D1); the lift offset, byte streams and a time per
     reading have no kind; how clients are typed.

6. **How many layers are there, and is the port the interface between all of them?**
   - Stands: *assumed*. One process (proposal A1) and one front end on the port (Q5, the user, 2026-11-11). A
     second port with a layer between is proposed (layer note); drivers past the port are add-on A5 in the log.
   - Hangs on it: the thread structure, where composites, curves and protocol drivers live, how a stall is seen
     from the cycle, what another front end attaches to; and which values protection can use, since whatever is
     computed or decoded past the port reaches no rule in its period (log D4).

7. **What is a command?**
   - Stands: *assumed*. One write to one target with one outcome; "applied" means carried by an acknowledged
     exchange (the proposal's pick, open question 3). A set of writes taken together is add-on U3 in the log;
     completion of a long operation is the proposal's known limit 5.
   - Hangs on it: both-or-neither moves, interlocked groups (the proposal's safety gap 1), composite axes, what
     a client call returns and when.

8. **What must reach a client, and what may be lost?**
   - Stands: partly *settled* by the user's statement of 2026-12-15 (periodic values through `Watch`, edges
     through the event stream, possibly a guard's own events; log, open question 14). *Open*: what an overrun
     does, whether a client chooses what it watches, the time base of a reading (a period number today), and
     history (fault history, counters, a trace per period).
   - Hangs on it: the list of lost function (log, *The spike*), the debug panel, the event queue's size.

## The core and the devices

9. **What is "the core", and is a core that stops changing a requirement or a direction?**
   - Stands: *settled* as wishes (log D1, D13: the core counts all shared period code). The spike did not reach
     it after four device families. Which design of the device interface is chosen is *open*: the log's
     frontier.
   - Hangs on it: the choice on that frontier, whether the device interface is published, where drivers live
     (log D16, a leaning).

10. **What is configured on site, and what is compiled?**
    - Stands: *settled* for wiring (log D14b: from the machine file, without a rebuild; the ring may be fixed at
      build time). *Open* for rules, composites and their parameters; the release-integration chat reads the
      user's words as "files edited on the machine, covered by a check without a bus" (layer note).
    - Hangs on it: question 3, the fingerprint (proposal, known limit 4), a ring as a compiled type (log, K6).

11. **What belongs to the generic part, and what to a machine?**
    - Stands: *settled* (generic split M1 to M5, 2026-11-03): a generic part without PolyMX knowledge, a
      machine's part that can move to its own repo, a protocol without machine names.
    - Hangs on it: where composites and machine rules live, the versioning between generic part, machine binary
      and client, question 9.

## Evidence and operation

12. **What counts as verified without the rig?**
    - Stands: *settled* that the stack runs without hardware on the real driver code (proposal R9). *Open* how a
      simulated device is checked against the real one: rig recordings are proposed, none exist, and several
      simulated devices had no manual behind them (log, *The spike*, D5). Simulation of the machine between the
      devices is parked (log D18).
    - Hangs on it: every result of the prototype, the spike and the redraft; when a run on the rig is required.

13. **What happens when part of the ring fails or changes?**
    - Stands: *assumed*. An exchange fails or succeeds for the whole ring (prototype); a ring that differs
      stays in PRE-OP; a device that rejoins is not designed (proposal, known limit 2).
    - Hangs on it: the mailbox's write path, freshness per device, questions 1 and 2.

14. **What is the timing model?**
    - Stands: *settled* as one period per machine (proposal Q4, 2026-11-11), paced by a timer; no distributed
      clocks. Discipline of code on the cycle thread is kept by tests, not by construction (log D6, a "could").
    - Hangs on it: the ECOMODUL at the current period (proposal, known limit 1), devices that need distributed
      clocks (`beckhoff-catalogue-coverage.md`), the designs that contain device code (log, K5 and H2).

## Foundations and path

15. **Which bus library, and what is bought instead of built?**
    - Stands: *open*. EtherCrab is assumed; `library-replacement.md` leaves `ros2_control` to a spike.
    - Hangs on it: the `Bus` interface, the master features the library lacks
      (`beckhoff-catalogue-coverage.md`).

16. **Is 0.0.5 converted step by step, or is the new server built beside it?**
    - Stands: *open*. The proposal's *Steps* and the generic split's *Migration* convert in place; the
      prototype, the spike and the redraft were built beside it.
    - Hangs on it: when 0.0.5's contracts break for the client, what the prototype is (a base or a study).
    - Added 2026-12-15: whether 0.0.5's gRPC interface can stay as a front end on the port, so clients change
      little, was asked by the user in the chat on the composition layer; the answer given there (Claude's, not
      judged) is summarised in `split-design-discussion.md`, *Front ends can be swapped*.

## Added after the first list

Numbers continue, so the numbers above keep their meaning.

17. **In which unit does a value exist at each interface, and where does the conversion sit?** (from the chat
    "Ethercat server higher-level abstractions", 2026-12-15; belongs with *The interface*)
    - Stands: *assumed*, never asked of the user; it is open question 2 of the layer note. The log has the
      device converting to the kind's unit and sign (J11, merged into O1); in the spike the ECOMODUL's axes are
      in increments with the conversion left above the port, and the ILR1040's unit is stated nowhere; the
      prototype's analog value is terminal counts; 0.0.5 converts per-mille and µm in its gRPC handlers
      (`server/src/signal_impl.rs`, `server/src/light_lift_impl.rs`).
    - Hangs on it: what a rule's thresholds in the machine file mean, whether a scale or a curve lives in a
      device crate or in a layer, the unit in the description clients see, the field-side signals of a plant
      model, one place per conversion.
