#!/usr/bin/env python3
"""Builds the architecture map from model.toml, the workspace's code and the design document.

    ./build.py              index the code, check, write out/
    ./build.py --no-index   reuse the last index while no source is newer than it
    ./build.py --accept     also record today's interfaces as the baseline that changes are shown against
    ./build.py --strict     exit 1 when a check reports an error

Writes out/architecture-map.html (one file, works offline) and out/site/ (the same page as
separate files, for publishing). See README.md.
"""

from __future__ import annotations

import argparse
import html
import json
import os
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from archmap import analysis, code, docs, export, model, scip, workspace  # noqa: E402

CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "architecture-map"
BASELINE = HERE / "interfaces.baseline.json"
OUT = HERE / "out"
WEB = HERE / "web"
VENDOR = HERE / "vendor"


def git_stamp(path: Path) -> dict:
    def run(*args: str) -> str:
        result = subprocess.run(["git", "-C", str(path), *args], capture_output=True, text=True)
        return result.stdout.strip() if result.returncode == 0 else ""

    return {"commit": run("rev-parse", "--short", "HEAD"), "dirty": bool(run("status", "--porcelain", "--", "."))}


def read_index(root: Path, index_path: Path, reuse: bool) -> tuple[bytes, float]:
    """The SCIP index and the moment indexing started. A cached index is reused only while no
    source is newer; sources written during indexing get one more indexing run."""
    if reuse and index_path.exists():
        started = index_path.stat().st_mtime
        if not workspace.changed_since(root, workspace.sources(root), started):
            return index_path.read_bytes(), started
        print("sources changed since the cached index", file=sys.stderr)
    for _ in range(2):
        print(f"indexing {root} ...", file=sys.stderr)
        data, started = workspace.scip_index(root, index_path, CACHE / "target")
        # The cache's time is when indexing started, so a later --no-index sees edits made during it.
        os.utime(index_path, (started, started))
        if not workspace.changed_since(root, workspace.sources(root), started):
            break
    return data, started


def bundle(data: dict) -> None:
    """Writes the page twice: as one self-contained file, and as files for publishing."""
    index = (WEB / "index.html").read_text().replace("__TITLE__", html.escape(data["meta"]["title"]))
    style = (WEB / "style.css").read_text()
    app = (WEB / "app.js").read_text()
    elk_api = (VENDOR / "elk-api.js").read_text()
    elk_worker = (VENDOR / "elk-worker.min.js").read_text()
    payload = json.dumps(data, separators=(",", ":"), ensure_ascii=False)

    site = OUT / "site"
    (site / "vendor").mkdir(parents=True, exist_ok=True)
    (site / "index.html").write_text(index)
    (site / "style.css").write_text(style)
    (site / "app.js").write_text(app)
    (site / "data.json").write_text(payload)
    (site / "vendor" / "elk-api.js").write_text(elk_api)
    (site / "vendor" / "elk-worker.min.js").write_text(elk_worker)

    def script_safe(text: str) -> str:
        return text.replace("</script", "<\\/script").replace("<!--", "<\\!--")

    single = (
        index.replace('<link rel="stylesheet" href="style.css">', f"<style>\n{style}\n</style>")
        .replace('<script src="vendor/elk-api.js"></script>', f"<script>\n{script_safe(elk_api)}\n</script>")
        .replace(
            '<script src="app.js"></script>',
            '<script type="text/plain" id="elk-worker-source">'
            + script_safe(elk_worker)
            + "</script>\n<script>window.ARCHITECTURE_DATA = "
            + script_safe(payload)
            + ";</script>\n<script>\n"
            + script_safe(app)
            + "\n</script>",
        )
    )
    for marker in ('href="style.css"', 'src="vendor/elk-api.js"', 'src="app.js"'):
        if marker in single:
            raise SystemExit(f"web/index.html: `{marker}` was not inlined; keep its tag as build.py expects")
    (OUT / "architecture-map.html").write_text(single)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--no-index", action="store_true", help="reuse the last SCIP index while no source is newer than it")
    parser.add_argument("--accept", action="store_true", help="record the interfaces as the baseline")
    parser.add_argument("--strict", action="store_true", help="exit 1 when a check reports an error")
    parser.add_argument("--model", type=Path, default=HERE / "model.toml")
    parser.add_argument("--quiet", action="store_true", help="print only the totals")
    args = parser.parse_args()

    try:
        the_model = model.load(args.model)
    except model.ModelError as error:
        print("model.toml has problems:", *error.problems, sep="\n  ", file=sys.stderr)
        return 2
    root = the_model.workspace
    try:
        crates = workspace.metadata(root)
        index_path = CACHE / (root.as_posix().strip("/").replace("/", "_") + ".scip")
        data, started = read_index(root, index_path, reuse=args.no_index)
    except workspace.ToolError as error:
        print(error, file=sys.stderr)
        return 2
    # Positions in a file written after indexing point at other text: such files stay out of the
    # map, and a finding names them.
    stale = workspace.changed_since(root, workspace.sources(root), started)
    documents_scip = [d for d in scip.read_index(data) if d.path not in stale]
    graph = code.build(root, documents_scip, {c.name: c.directory for c in crates})
    documents = {key: docs.parse(key, path) for key, path in the_model.documents.items()}
    result = analysis.analyse(the_model, graph, crates, documents, stale)

    snapshot = export.interface_snapshot(graph, result)
    baseline = json.loads(BASELINE.read_text()) if BASELINE.exists() else None
    changes = export.compare_snapshots(baseline["interfaces"], snapshot) if baseline else []
    if args.accept:
        BASELINE.write_text(json.dumps({"accepted": time.strftime("%Y-%m-%d %H:%M"), "interfaces": snapshot}, indent=1) + "\n")
        print(f"baseline written: {BASELINE.name}", file=sys.stderr)
        baseline, changes = json.loads(BASELINE.read_text()), []

    meta = {
        "built": time.strftime("%Y-%m-%d %H:%M"),
        "workspace": str(root),
        "git": git_stamp(root),
        "baseline": baseline["accepted"] if baseline else None,
        "stale": stale,
    }
    page_data = export.build_data(the_model, graph, crates, documents, result, meta, changes)
    OUT.mkdir(exist_ok=True)
    bundle(page_data)

    counts = Counter(f.severity for f in result.findings)
    if not args.quiet:
        for severity in analysis.SEVERITIES[:2]:
            for finding in result.findings:
                if finding.severity == severity:
                    print(f"{severity}: [{finding.rule}] {finding.message}")
    print(
        f"{len(graph.items)} items, {len(result.interface_items)} interfaces; "
        f"{counts['error']} errors, {counts['warning']} warnings, {counts['info']} notes; "
        + (f"{len(changes)} interface changes since the baseline. " if baseline else "no baseline (--accept). ")
        + f"Open {OUT / 'architecture-map.html'}",
        file=sys.stderr,
    )
    return 1 if args.strict and counts["error"] else 0


if __name__ == "__main__":
    sys.exit(main())
