"""Runs the tools that read a Cargo workspace: cargo metadata and rust-analyzer's SCIP indexer."""

from __future__ import annotations

import glob
import json
import os
import shutil
import subprocess
import time
from dataclasses import dataclass
from pathlib import Path


class ToolError(Exception):
    pass


@dataclass
class Dependency:
    name: str
    kind: str  # normal, dev, build
    optional: bool
    features: list[str]  # the crate's own features that turn an optional dependency on


@dataclass
class Crate:
    name: str
    directory: str  # relative to the workspace root
    dependencies: list[Dependency]
    targets: list[tuple[str, str]]  # (kind, name)
    features: dict[str, list[str]]


def metadata(root: Path) -> list[Crate]:
    """The workspace's own packages, without resolving the registry (works offline)."""
    result = subprocess.run(
        ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"],
        cwd=root,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise ToolError(f"cargo metadata in {root} failed:\n{result.stderr.strip()}")
    data = json.loads(result.stdout)
    crates = []
    for package in data["packages"]:
        features = package.get("features", {})
        dependencies = []
        for dep in package["dependencies"]:
            name = dep.get("rename") or dep["name"]
            enabling = [f for f, wants in features.items() if f"dep:{name}" in wants or name in wants]
            dependencies.append(Dependency(dep["name"], dep["kind"] or "normal", bool(dep.get("optional")), enabling))
        targets = [(t["kind"][0], t["name"]) for t in package["targets"]]
        directory = str(Path(package["manifest_path"]).parent.resolve().relative_to(root.resolve()))
        crates.append(Crate(package["name"], directory, dependencies, targets, features))
    return crates


def find_rust_analyzer() -> str:
    """$RUST_ANALYZER, then rust-analyzer on PATH if it runs, then the one VS Code's extension ships."""
    if os.environ.get("RUST_ANALYZER"):
        return os.environ["RUST_ANALYZER"]
    candidates = []
    on_path = shutil.which("rust-analyzer")
    if on_path:
        candidates.append(on_path)
    pattern = os.path.expanduser("~/.vscode*/extensions/rust-lang.rust-analyzer-*/server/rust-analyzer")
    candidates += sorted(glob.glob(pattern), key=os.path.getmtime, reverse=True)
    for candidate in candidates:
        probe = subprocess.run([candidate, "--version"], capture_output=True, text=True)
        if probe.returncode == 0:
            return candidate
    raise ToolError(
        "no working rust-analyzer: set RUST_ANALYZER, install it with `rustup component add rust-analyzer`, "
        "or install VS Code's rust-analyzer extension"
    )


def scip_index(root: Path, output: Path, target_dir: Path) -> tuple[bytes, float]:
    """Indexes the workspace. Returns the index and the time the indexer started."""
    analyzer = find_rust_analyzer()
    output.parent.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(target_dir), CARGO_BUILD_BUILD_DIR=str(target_dir))
    started = time.time()
    result = subprocess.run(
        [analyzer, "scip", str(root), "--output", str(output)], cwd=root, capture_output=True, text=True, env=env
    )
    if result.returncode != 0 or not output.exists():
        raise ToolError(f"rust-analyzer scip failed:\n{result.stderr.strip()[-3000:]}")
    return output.read_bytes(), started


def sources(root: Path) -> list[str]:
    """The workspace's Rust sources and manifests, relative to `root`, build output left out."""
    out = []
    for path in root.rglob("*"):
        relative = path.relative_to(root)
        if any(part == "target" or part.startswith(".") for part in relative.parts):
            continue
        if path.suffix == ".rs" or path.name == "Cargo.toml":
            out.append(relative.as_posix())
    return sorted(out)


def changed_since(root: Path, files: list[str], moment: float) -> list[str]:
    """The files written after `moment`: the index may not match them."""
    return [f for f in files if (root / f).exists() and (root / f).stat().st_mtime > moment]
