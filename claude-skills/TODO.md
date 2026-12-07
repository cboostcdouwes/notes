# TODO

Most important first.

- **The design skill ends in a frontier, not a pick; a refinement skill follows it** (user, 2026-11-30). The rounds
  prune by ranking: the user finds that being made to decide prunes designs badly. Agreed so far:
  - Verdicts become not applicable (fails a verified must), dominated by a named option, or on the frontier,
    computed by `research/skills/design/scripts/frontier.py` from *Matrix*. No leader, no recommendation, no
    leader-only draft; the rounds stop on no new requirement and no frontier change. *Decision* becomes optional,
    filled in only if and when the user chooses.
  - After the rounds, priority questions derived from the conflicts between the frontier's designs (multiple
    choice), not a fixed list of qualities.
  - Then a refinement skill, unattended: about 10 steps for the most promising designs on the frontier, each step
    checked by an independent agent against the confirmed requirements. No pick afterwards: the flow is for
    uncovering designs.
  - Measured 2026-11-30 on the 15 logs here (20 matrix tables, 440 option rows; only 6 logs parse as written, the
    others need the template's one table, priority row and marks): 211 rows on the frontier, 182 dominated, 47
    not applicable. 154 of the 211 are there only because they have unknown cells; fully scored matrices have a
    frontier of 1 to 5. Of 215 rows the logs marked trailing, 92 are on the frontier, 24 of them fully scored.
  - Done: `frontier.py` with tests (`tests/test_frontier.py`); the skill doesn't call it yet, so `SKILL.md` and the
    skill's README don't name it.
  - Next: rewrite Phases 4-6, the checklists, `checks/rejection.md`, `decision.md`, the log template's verdicts and
    the skill's README around the frontier; then the refinement skill, after measuring whether a checker scores the
    same design the same twice.
  - Open: what makes a frontier design "most promising" without an agent ranking them; whether unknown cells on
    frontier options must be filled before the rounds may stop.

- **`programming` plugin, added 2026-12-06 from another session's review plugin with every name changed** (user
  chose them: coder, main agent, review/accept/reject/defer, draft/ + .drafts/, update/branch-changed,
  preview/test-pending/cleanup, variant, batch/brief/queued, "implementation", drafts.sh, permissions.py).
  - Skill name is a placeholder: "something like programming:implement", to be decided later.
  - Done 2026-12-06: skill README with flowchart and file table, third-person description, step numbering,
    `tests/test_drafts.py` and `tests/test_permissions.py` (temporary repos only).
  - Not yet tested in a fresh session on a real task, as this repo's CLAUDE.md asks.

- **The design skill's description is 1,030 characters**, over the Agent Skills limit of 1,024. It loads in Claude
  Code, which cuts the listing at 1,536, but would fail on claude.ai or the Skills API. Low urgency; trim it in the
  next change to `research/skills/design/SKILL.md`.

- **Animated SVG in the design skill's README**: only once the skill is "done" (user, 2026-10-31); until then it
  would drift from `SKILL.md` with every change. Prototype: `design-flow.svg`, from `make_svg.py`. Before
  publishing: compare it with `SKILL.md` as it is then; add a reduced-motion fallback (it freezes near-empty at 0 s);
  the theme follows the OS setting, not GitHub's. Consider keeping the Mermaid flowchart beside it, as the reviewable
  text version.
