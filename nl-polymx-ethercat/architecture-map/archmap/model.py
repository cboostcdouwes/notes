"""Loads and checks model.toml, the hand-written part of the map. Its schema is in README.md."""

from __future__ import annotations

import tomllib
from dataclasses import dataclass, field
from pathlib import Path

NODE_KINDS = {
    "group",  # a box around other nodes
    "process",  # a running program
    "part",  # a part of the design; its interfaces are checked
    "crate",  # a crate of its own within a part; its interfaces are checked
    "component",  # a piece of a part, for the view only
    "client",
    "library",
    "data",
    "hardware",
    "device",
}
BOUNDARY_KINDS = {"part", "crate"}
STATUSES = {"built", "planned", "todo", "external"}
ROLES = {
    "wiring",  # puts the other parts together, so it uses all of them: its arrows are drawn faint
    "tool",  # development and test support: hidden unless the page's view asks for it
}
INTERFACE_STATUSES = {"todo", "planned"}


class ModelError(Exception):
    """model.toml cannot be used: the messages say where."""

    def __init__(self, problems: list[str]):
        super().__init__("\n".join(problems))
        self.problems = problems


@dataclass
class Node:
    id: str
    name: str
    kind: str
    parent: str | None
    status: str | None  # None: built when it has code, else as its kind implies
    code: list[str]  # "<crate>" or "<crate>/<module path, / separated>"
    doc: str | None
    row: str | None
    note: str
    must_not_depend: list[str]
    must_not_use_packages: list[str]
    packages: list[str]
    collect_externals: bool
    boundary: bool
    role: str | None
    order: int


@dataclass
class Interface:
    id: str
    name: str
    owner: str
    items: list[str]
    exclude: list[str]
    doc: list[str]
    status: str | None
    consumers: list[str]
    note: str
    shared: bool  # types every side names: its uses are listed, not drawn
    order: int


@dataclass
class Flow:
    source: str
    target: str
    label: str
    order: int


@dataclass
class Model:
    path: Path
    title: str
    workspace: Path
    documents: dict[str, Path]
    design: str
    nodes: dict[str, Node]
    interfaces: dict[str, Interface]
    flows: list[Flow]
    allow_external: list[str] = field(default_factory=list)

    def ancestors(self, node_id: str) -> list[str]:
        out, current = [], self.nodes[node_id].parent
        while current:
            out.append(current)
            current = self.nodes[current].parent
        return out

    def boundary_of(self, node_id: str) -> str | None:
        """The node itself or its nearest ancestor whose interfaces are checked."""
        for candidate in [node_id, *self.ancestors(node_id)]:
            if self.nodes[candidate].boundary:
                return candidate
        return None

    def within(self, node_id: str, ancestor: str) -> bool:
        return node_id == ancestor or ancestor in self.ancestors(node_id)


def _strings(value, where: str, problems: list[str]) -> list[str]:
    if value is None:
        return []
    if isinstance(value, str):
        return [value]
    if isinstance(value, list) and all(isinstance(v, str) for v in value):
        return value
    problems.append(f"{where}: expected a string or a list of strings")
    return []


def _keys(table: dict, allowed: set[str], where: str, problems: list[str]) -> None:
    for key in table:
        if key not in allowed:
            problems.append(f"{where}: unknown key `{key}`")


def load(path: Path) -> Model:
    problems: list[str] = []
    try:
        data = tomllib.loads(path.read_text())
    except tomllib.TOMLDecodeError as error:
        raise ModelError([f"{path}: {error}"]) from error
    base = path.parent
    _keys(data, {"map", "node", "interface", "flow"}, str(path.name), problems)
    head = data.get("map", {})
    _keys(head, {"title", "workspace", "documents", "design", "allow_external"}, "[map]", problems)
    documents = {key: (base / value).resolve() for key, value in head.get("documents", {}).items()}
    for key, doc_path in documents.items():
        if not doc_path.exists():
            problems.append(f"[map] documents.{key}: {doc_path} does not exist")
    design = head.get("design", next(iter(documents), ""))
    if design and design not in documents:
        problems.append(f"[map] design: `{design}` is not one of the documents")
    workspace = (base / head.get("workspace", ".")).resolve()
    if not (workspace / "Cargo.toml").exists():
        problems.append(f"[map] workspace: no Cargo.toml in {workspace}")

    nodes: dict[str, Node] = {}
    node_keys = {
        "id", "name", "kind", "parent", "status", "code", "doc", "row", "note", "must_not_depend",
        "must_not_use_packages", "packages", "collect_externals", "boundary", "role",
    }
    for order, raw in enumerate(data.get("node", [])):
        where = f"node {raw.get('id', f'#{order + 1}')}"
        _keys(raw, node_keys, where, problems)
        if "id" not in raw:
            problems.append(f"{where}: no `id`")
            continue
        if raw["id"] in nodes:
            problems.append(f"{where}: the id is used twice")
            continue
        kind = raw.get("kind", "part")
        if kind not in NODE_KINDS:
            problems.append(f"{where}: kind `{kind}` is not one of {sorted(NODE_KINDS)}")
        status = raw.get("status")
        if status is not None and status not in STATUSES:
            problems.append(f"{where}: status `{status}` is not one of {sorted(STATUSES)}")
        role = raw.get("role")
        if role is not None and role not in ROLES:
            problems.append(f"{where}: role `{role}` is not one of {sorted(ROLES)}")
        nodes[raw["id"]] = Node(
            id=raw["id"],
            name=raw.get("name", raw["id"]),
            kind=kind,
            parent=raw.get("parent"),
            status=status,
            code=_strings(raw.get("code"), where, problems),
            doc=raw.get("doc"),
            row=raw.get("row"),
            note=raw.get("note", ""),
            must_not_depend=_strings(raw.get("must_not_depend"), where, problems),
            must_not_use_packages=_strings(raw.get("must_not_use_packages"), where, problems),
            packages=_strings(raw.get("packages"), where, problems),
            collect_externals=bool(raw.get("collect_externals", False)),
            boundary=bool(raw.get("boundary", kind in BOUNDARY_KINDS)),
            role=role,
            order=order,
        )
    for node in nodes.values():
        if node.parent is not None and node.parent not in nodes:
            problems.append(f"node {node.id}: parent `{node.parent}` is no node")
        for other in node.must_not_depend:
            if other not in nodes:
                problems.append(f"node {node.id}: must_not_depend names `{other}`, which is no node")
    # A parent chain must end.
    for node in nodes.values():
        seen, current = set(), node.id
        while current is not None and current in nodes:
            if current in seen:
                problems.append(f"node {node.id}: its parents form a loop")
                break
            seen.add(current)
            current = nodes[current].parent

    interfaces: dict[str, Interface] = {}
    interface_keys = {"id", "name", "owner", "items", "exclude", "doc", "status", "consumers", "note", "shared"}
    for order, raw in enumerate(data.get("interface", [])):
        where = f"interface {raw.get('id', f'#{order + 1}')}"
        _keys(raw, interface_keys, where, problems)
        if "id" not in raw or "owner" not in raw:
            problems.append(f"{where}: needs `id` and `owner`")
            continue
        if raw["id"] in interfaces:
            problems.append(f"{where}: the id is used twice")
            continue
        if raw["owner"] not in nodes:
            problems.append(f"{where}: owner `{raw['owner']}` is no node")
        status = raw.get("status")
        if status is not None and status not in INTERFACE_STATUSES:
            problems.append(f"{where}: status `{status}` is not one of {sorted(INTERFACE_STATUSES)}")
        consumers = _strings(raw.get("consumers"), where, problems)
        for consumer in consumers:
            if consumer not in nodes:
                problems.append(f"{where}: consumer `{consumer}` is no node")
        interfaces[raw["id"]] = Interface(
            id=raw["id"],
            name=raw.get("name", raw["id"]),
            owner=raw["owner"],
            items=_strings(raw.get("items"), where, problems),
            exclude=_strings(raw.get("exclude"), where, problems),
            doc=_strings(raw.get("doc"), where, problems),
            status=status,
            consumers=consumers,
            note=raw.get("note", ""),
            shared=bool(raw.get("shared", False)),
            order=order,
        )

    flows: list[Flow] = []
    for order, raw in enumerate(data.get("flow", [])):
        where = f"flow #{order + 1}"
        _keys(raw, {"from", "to", "label"}, where, problems)
        for end in ("from", "to"):
            if raw.get(end) not in nodes:
                problems.append(f"{where}: `{end}` = `{raw.get(end)}` is no node")
        flows.append(Flow(raw.get("from", ""), raw.get("to", ""), raw.get("label", ""), order))

    if problems:
        raise ModelError([f"{path.name}: {p}" for p in problems])
    return Model(
        path=path,
        title=head.get("title", "Architecture"),
        workspace=workspace,
        documents=documents,
        design=design,
        nodes=nodes,
        interfaces=interfaces,
        flows=flows,
        allow_external=_strings(head.get("allow_external"), "[map]", problems),
    )
