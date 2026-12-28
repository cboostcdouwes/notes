# Fix sled that cannot be enabled again after a stop

After a stop, the sled could not be homed again once the drive had left
Operation Enabled, for example through the light curtain. Only a server restart
helped. Refs #114.

**Cause.** A stop latches Halt (controlword bit 8) until the next home or move.
The driver also sent that bit while enabling the drive, and the iX7NH then stayed
in Switched On (0x23). A fault reset sets the same latch, so it should have the
same problem.

**Fix.** The bits that command motion (start, change immediately, Halt) are now
set in one function and sent only in Operation Enabled. The latch itself is kept:
once the drive is enabled, Halt is sent again until a new home or move, so a
stopped move is not resumed. The first frame or two after enabling go out
without Halt.

`exchange` is split out of `update` so tests can run a full cycle on plain images.

**Tested**
- New unit tests: enabling after a stop, after a fault reset and with a stop
  during enabling; Halt returning once enabled; homing afterwards. They fail
  without the fix.
- `cargo test --workspace` passes.

**Still to check on the machine**
- [ ] Stop a move, open and close the safety circuit: the drive reaches
      Operation Enabled, the sled stays still, and homing completes.
- [ ] Open the safety circuit during a move: the move does not continue after
      closing it.

That Halt blocks enabling is inferred from the capture in #114; the manual does
not state it. The ECOMODUL is not affected: it stops with Quick Stop.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
