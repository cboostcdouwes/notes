# Round 1, lens G: fields far from software

## The problem under other names

| Field | What it calls this |
|---|---|
| Nervous system | Layered motor control: spinal reflexes and pattern generators under descending commands; thalamic gating of what reaches the cortex |
| Telephone exchange | Common control of many calls at once; the Intelligent Network's split of switching from service logic |
| Railway, power grid | Route setting above the interlocking; SCADA reporting by exception and control authority (local/remote) |
| Air traffic control, kitchens | Reporting contracts and clearances; the expediter between the dining room and the stations |

- Wider: who may decide what, how close to the hardware, and who is told about it.
- Narrower: after an input changes, the next command reaches the queue before the next period, while other traffic is served.
- Inverted: if clients were as fast as the server, no behaviour would need a place in it, and the server would only translate and deliver. So the place for behaviour can be judged by what it has that a client lacks: nearness to the port.

## Worked-out options

G1. A stack of layers, each offering upward the same port-shaped interface it consumes downward (from subsumption and layered motor control).
- The abstraction layer takes the port and offers a port of machine-level targets. The machine's behaviours are a layer that takes that and offers it again. Client serving sits on top. A layer passes through what it does not handle, and may add, replace or suppress targets and commands.
- One thread can run the whole stack: each layer's step is called with the new state and events, bottom to top, then commands flow down. A reaction is then inside one wake-up.
- R17: the raw targets pass through, or a debug client attaches to a lower level.
- Cost: every layer must preserve order (R4) and map command identities so outcomes return to the right giver (R6). A slow handler delays all layers (not the cycle, given R2 at the port). The interface must be expressive enough for virtual targets and multi-step commands.
- Source: https://en.wikipedia.org/wiki/Subsumption_architecture

G2. A common-control exchange: one run-to-completion loop that owns the port and steps a small state record for every live client command and every behaviour (the registers and markers of a switch).
- No task per sequence. A behaviour is a state machine `step(event, state) -> commands + next wait`, written in the machine crate and registered through a trait. A marker takes a case only for the part it handles, then releases it.
- Armed detection points, from the Intelligent Network: each record tells the loop which signal changes and deadlines it waits for, so only those records are stepped. An armed point is either "notify me" or "halt this case until I answer".
- Cost: handlers must not block, so a behaviour reads as a state machine, not as straight-line code. Network encoding and sockets live on other threads behind bounded queues, which adds one hop for clients.
- Sources: https://en.wikipedia.org/wiki/Intelligent_Network, https://patents.google.com/patent/US4002851A/en

G3. The expediter: a machine behaviour is an ordinary client that happens to live in the server process, using the same client API over an in-memory connection.
- No separate behaviour mechanism: the machine crate spawns code against the client interface (give command, await outcome, follow target). R1, R4, R5, R17 are inherited from client handling.
- The same behaviour source could run remotely for testing, or move out of the server.
- The expediter's hold-and-fire: a client can start a behaviour by writing a "hand-over requested" virtual target and follow its progress on another.
- Cost: speed depends on the client path, so that path must be cheap in memory (no serialisation). One task wake-up per step unless the connection is polled on the port thread. The API must be usable both ways.
- Source: https://doc.toasttab.com/doc/platformguide/platformKDSWorkflowUsingCoursePacing.html (hold and fire)

G4. Conditional clearances: a behaviour is data, a list of steps "when condition, command, expect within time, else", which the port owner executes.
- The machine crate builds the lists (hand-over: about ten rows). The executor is generic and small, written once. A step can be read back and reported: the current row is the progress, a failed row names what did not happen.
- Because the next step is pre-loaded, the executor issues it in the same wake-up as the event.
- A later extension lets clients submit a list.
- Cost: branching, loops and computation (the plotter's Bezier splitting) do not fit a table without growing it into a language; those need another mechanism. The generic crate gains the executor (once, so R10 holds afterwards). R16 excludes a client-side condition mechanism, so client submission is extra scope.
- Sources: https://www.faa.gov/air_traffic/publications/atpubs/atc_html/chap14_section_2.html, contrast with https://www.isa.org/standard/isa-tr88-00-02

G5. A pattern generator per behaviour: a free-running producer with its own rhythm that clients only modulate, fed back by events.
- For the plotter: clients push node batches into the generator's bounded buffer; the generator turns them into linear moves and keeps a set depth of moves outstanding in the port, issuing one for each outcome that returns (credit flow). Descending commands change speed, pause, or abandon. It reports consumed nodes back.
- For the hand-over: a generator that is triggered once and runs through its phases, with input changes resetting its phase.
- Each generator is its own thread or async task; a thin port owner relays between them and the port.
- Cost: a shared command queue means one greedy generator fills it and others wait (R5), so per-source credit is needed while keeping arrival order (R4). R3: a generator must keep draining after its client leaves.
- Source: https://pmc.ncbi.nlm.nih.gov/articles/PMC8355562

G6. Reporting contracts with a loss flag: a client's connection is a set of contracts (periodic "how often", event "what changed", demand "what now"), and each has its own bounded buffer that says when it overflowed (air traffic ADS-C, grid DNP3 and IEC 61850).
- A thalamus-like relay between port and clients keeps the map from target to interested contracts; anything nobody named is dropped there (R1).
- Each client has a bounded mailbox drained by its own writer (R7): outcomes reserved per outstanding command and never dropped (R6); changes queued with sequence numbers and an overflow mark (R8), followed by a fresh snapshot (the "integrity poll"); periodic values a single overwritten slot.
- Buffered reports with resume-from-id let a reconnecting client catch up (optional, beyond the requirements).
- Cost: bookkeeping per client and contract; protocol must carry contract ids and sequence numbers. Answers the delivery side only, not behaviours.
- Sources: https://www.icao.int/sites/default/files/NACC/MeetingDocs/2026/ADSC/04%20Presentations%20-%20Presentaciones/ADSC-CPDLC-P12-DataLinkPractice-ENG.pdf, https://tprojects.schneider-electric.com/GeoSCADAHelp/Geo%20SCADA%202021/Content/DNP3DriverGuide/EventBufferOverflowAlarm.htm

G7. Route setting: before acting, a behaviour or client sets a route, a named claim on the outputs and axes it will use, granted whole and released step by step, with a local/remote switch for debugging.
- A front-end "interlocking" grants or refuses claims; commands on a claimed target from anyone else are refused (or wait) until release. A debug client takes local control of one target, which visibly cancels the route using it.
- Solves two behaviours, or a behaviour and a client, driving the same hardware at once, which none of the requirements states. Worth asking the user whether that happens.
- R4 holds (nothing overtakes), but refusal or waiting is new behaviour, and it must not be presented as safety (the reason behind R4).
- Cost: claims to declare per behaviour, release on disconnect or failure, a target-to-holder table.
- Sources: https://railwaynews.net/wiki/the-digital-navigator-how-route-setting-systems-manage-traffic, https://www.manualslib.com/manual/1283071/Abb-Reg670.html?page=506

G8. Motor synergies: the machine is described to clients as a table of virtual targets, each a declared mapping onto real ones, applied in both directions.
- The machine crate declares mappers from a few generic kinds (offset, curve, limit, two-axes-as-one) or its own implementation: command down (virtual to one or more real), value and outcome up (real to virtual, outcomes of the parts joined into one). Clients' vocabulary holds only virtual names; raw signals sit under a separate debug namespace (R17).
- Behaviours command virtual targets too, so calibration applies to them without extra code.
- Cost: joined outcomes and partial failure (one of two axes refuses) need rules; two commands for one virtual command must enter the queue together or order can interleave; driving a raw signal under a synergy makes the virtual value inconsistent and that needs a shown state. Covers the abstraction side only.
- Sources: https://pure.psu.edu/en/publications/motor-synergies-and-the-equilibrium-point-hypothesis/, https://pmc.ncbi.nlm.nih.gov/articles/PMC4656836

## Other titles

- Flight strips: each taken command is one record with exactly one holder, handed over until its outcome is delivered or discarded.
- Commander's intent: clients name a goal state and a machine planner works out the steps.
- Three echelons: skills, a sequencer and a slow planner, with the sequencer on the port thread (https://u.cs.biu.ac.il/~galk/teach/current/intsys/readings/on-three-layer-arch-tla-1998.pdf).
- Reflex arc beside the cortex: behaviours run on the port thread, all client traffic on an async runtime behind it.
- A sector per thread: the machine is divided into zones, each with its own behaviour owner and hand-off between zones.
- Wire service: one numbered feed per target, and local programs read it from shared memory.
- Efference copy: behaviours act on the predicted effect of their last command and correct when the state disagrees.
- Ticket rail: every command from every source goes on one visible ordered rail that any debug client can read.
- A PLC-style second soft scan in the front end that runs behaviour every time a state arrives.
- Operator-armed remedial scheme: clients only arm and disarm behaviours compiled into the server.
- Gain control: clients turn down the rate or deadband of a feed rather than losing items from it.
- Switchboard: the generic server only patches client lines to machine-crate services, each of which owns a set of targets.
