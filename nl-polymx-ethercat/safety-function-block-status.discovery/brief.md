# Problem

For each of a safety PLC's function blocks, three consumers must be able to see the block's current state and
diagnosis, so they can say which device stopped a machine cell or faulted: a separate application process (it works
out the cause of a stop and shows faults on its operator screen), a commissioning/debug tool, and the machine server's
own log. For the cycle in which the safety PLC's "run enabled" bit falls, the application must be able to see the
block values exactly as they were in that cycle, alongside that cycle's live status bits. Today the machine server
reads these values from the fieldbus every cycle, but no client can see them.

## Facts about the situation
- Fieldbus: EtherCAT, cycle 10 ms. The machine server (Rust) is the bus master and exchanges process data every
  cycle. Applications are separate processes (Python) that talk to the server over its existing gRPC API; they see
  values 12–20 ms late, with scheduling gaps up to 560 ms.
- Safety PLC: Beckhoff EK1960 (TwinSAFE). Its project maps 7 function-block info entries, each 24 bits packed:
  State (8-bit: 0 undefined/no data, 1 RUN, 2 STOP, 3 SAFE/tripped, 4 ERROR, 5 RESET, 6 START) and Diag (16-bit;
  bit 0 = the device's two channels disagree). Blocks: four E-stops, a robot E-stop, a light curtain, a door. The
  state is latched; the 29 live status bits are not.
- The safety project is still unverified: blocks may be added, removed, renamed or moved in the process image. The
  server can read the device's PDO mapping (object index, subindex, bit offset) at start-up but the mapping carries no
  block names.
- The signals are not safety-rated: display, sequencing and logging only.
- Client and server are released together (lockstep); breaking the client protocol with a version bump is acceptable.

# Requirements
| # | Requirement | Priority |
|---|---|---|
| R1 | The application, the debug tool and the server's log can each see every function block's current state and diagnosis | must |
| R2 | A client gets each block's name (as in the safety project) with its values, without a client-side list of blocks | should |
| R4 | For the cycle in which "run enabled" falls, a client can see the block states and diagnosis exactly as they were in that cycle, alongside that cycle's live status bits, despite client latency | must |
| R5b | While the block data is absent (device not running, before init), a client sees state 0 (undefined), never a stale state | should |
| R6 | A change of the safety project (blocks added, removed, renamed or moved) needs no server code change | should |
| Constraint | Clients reach the server through its client API (gRPC today); the server runs as a separate process from the application | fixed |

Brief intermediate states between reads may be missed: clients only need the current state (plus the edge-cycle values of R4).
