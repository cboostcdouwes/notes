"""Joins the model, the code and the design document, and checks them against each other.

Every check is a function `check_<rule>` that returns findings; RULES lists them with what each
one means. The page shows the findings and the subjects they name.
"""

from __future__ import annotations

import re
from collections import defaultdict
from dataclasses import dataclass, field

from .code import MEMBER_KINDS, TYPE_KINDS, CodeGraph, Item
from .docs import DocItem, Document, Section, find_row, find_section
from .model import Model
from .workspace import Crate

TOP_KINDS = TYPE_KINDS | {"fn", "const", "static", "macro", "impl"}
SEVERITIES = ("error", "warning", "info")


@dataclass
class Finding:
    rule: str
    severity: str
    message: str
    subjects: list[str]  # node ids, code:<item id>, if:<interface id>, sec:<section id>
    evidence: list[dict] = field(default_factory=list)


# rule -> (severity, what it checks); README.md and the page read this table.
RULES = {
    "model": ("error", "model.toml names code, sections or nodes that do not exist"),
    "unclaimed-crate": ("warning", "A crate of the workspace belongs to no node of the model"),
    "selector-empty": ("error", "An interface's item selector matches no public item"),
    "interface-overlap": ("warning", "One item is selected by two interfaces at the same precedence"),
    "interface-foreign": ("warning", "An interface lists an item whose code belongs to another part than the interface's owner"),
    "forbidden-dependency": ("error", "A part uses, or its crate depends on, a part or package its rules forbid"),
    "undeclared-use": ("warning", "A part uses an item of another part that is in none of that part's interfaces"),
    "interface-leak": ("warning", "An interface's signature names a type that is in no interface, or an external crate's type"),
    "settled-missing": ("error", "A name the design document marks as settled is not in the code"),
    "doc-missing": ("warning", "An item or member the design document defines is not in the code"),
    "doc-differs": ("warning", "A signature in the design document differs from the code's"),
    "doc-incomplete": ("warning", "A struct's field or an enum's variant in the code is not in the design document"),
    "undesigned": ("warning", "An interface item is defined by no Rust block of the design document"),
    "no-design": ("info", "An interface has no design section; or its section is a TODO"),
    "public-unused": ("info", "A public item of a part is in no interface and no other part uses it"),
    "cycle": ("warning", "Parts depend on each other in a cycle"),
    "stale-index": ("warning", "A source file changed after the code was indexed"),
}


@dataclass
class Analysis:
    owner: dict[str, str]  # code item id -> model node id
    interface_of: dict[str, str]  # code item id (top item) -> interface id
    interface_items: dict[str, list[str]]  # interface id -> top item ids
    external_nodes: dict[str, str]  # package -> node id
    auto_nodes: list[dict]  # nodes added for external crates
    uses: dict[tuple[str, str], dict]  # (consumer boundary, interface id) -> {count, items}
    specs: dict[str, list[dict]]  # interface id -> design items compared with the code
    doc_matches: dict[int, str | None]
    findings: list[Finding]
    node_status: dict[str, str]


def _top(item_id: str, items: dict[str, Item]) -> str:
    """The item itself, or the type or function a member or nested item belongs to."""
    current = items.get(item_id)
    while current is not None and current.kind not in TOP_KINDS and current.kind not in ("module", "crate", "target"):
        current = items.get(current.parent or "")
    if current is None:
        return item_id
    # A method of an impl on an external type is listed under the module.
    return current.id


def _key(signature: str) -> str:
    """A signature reduced to what a comparison should see."""
    text = re.sub(r"#\[[^\]]*\]", "", signature)
    text = re.sub(r"\bpub(\([^)]*\))?\s+", "", text)
    text = re.sub(r"\b(?:[a-z_][a-z0-9_]*::)+(?=[A-Za-z_])", "", text)
    text = re.sub(r"\s+", " ", text).strip().rstrip(";,").strip()
    text = re.sub(r"(?<=\W) | (?=\W)", "", text)
    text = re.sub(r",(?=[)>\]}])", "", text)
    # `mut` on a parameter binds it; it is not part of the interface.
    text = re.sub(r"(?<=[(,])mut (?=\w)", "", text)
    return _canonical_bounds(text)


def _close(text: str, start: int) -> int:
    pairs = {"<": ">", "(": ")", "[": "]", "{": "}"}
    opener, closer, depth = text[start], pairs[text[start]], 0
    for k in range(start, len(text)):
        if text[k] == opener and not (opener == "<" and text[k - 1 : k] == "-"):
            depth += 1
        elif text[k] == closer and not (closer == ">" and text[k - 1 : k] in ("-", "=")):
            depth -= 1
            if depth == 0:
                return k
    return len(text) - 1


def _split(text: str, separator: str) -> list[str]:
    parts, depth, begin = [], 0, 0
    for k, c in enumerate(text):
        if c in "<([{" and not (c == "<" and text[k - 1 : k] == "-"):
            depth += 1
        elif c in ">)]}" and not (c == ">" and text[k - 1 : k] in ("-", "=")):
            depth -= 1
        elif depth == 0 and text.startswith(separator, k):
            parts.append(text[begin:k])
            begin = k + len(separator)
    parts.append(text[begin:])
    return [p for p in parts if p]


def _bound_split(entry: str) -> tuple[str, str]:
    """`F::Config:DeserializeOwned` -> (`F::Config`, `DeserializeOwned`)."""
    for k, c in enumerate(entry):
        if c == ":" and entry[k + 1 : k + 2] != ":" and entry[k - 1 : k] != ":":
            return entry[:k], entry[k + 1 :]
    return entry, ""


def _canonical_bounds(key: str) -> str:
    """A function's bounds in one sorted list, whether written in `<...>` or in `where`."""
    head = re.match(r"^(.*?\bfn \w+)", key)
    if not head:
        return key
    rest = key[head.end() :]
    generics = ""
    if rest.startswith("<"):
        end = _close(rest, 0)
        generics, rest = rest[1:end], rest[end + 1 :]
    if not rest.startswith("("):
        return key
    end = _close(rest, 0)
    params, rest = rest[: end + 1], rest[end + 1 :]
    where = re.search(r"(?:(?<=\W)|(?<= ))where ", rest)
    clause = ""
    if where:
        rest, clause = rest[: where.start()].strip(), rest[where.end() :]
    names, bounds = [], set()
    for entry in _split(generics, ","):
        name, bound = _bound_split(entry)
        names.append(name)
        for b in _split(bound, "+"):
            bounds.add(f"{name}:{b}")
    for entry in _split(clause, ","):
        name, bound = _bound_split(entry.strip())
        for b in _split(bound, "+"):
            bounds.add(f"{name}:{b}")
    out = f"{head.group(1)}<{','.join(names)}>{params}{rest}" if names else f"{head.group(1)}{params}{rest}"
    return out + (" where " + ",".join(sorted(bounds)) if bounds else "")


def _code_signature(item: Item) -> str:
    return item.source or item.signature


_MEMBER_MATCH = {"fn": {"method", "fn"}, "field": {"field"}, "variant": {"variant"}, "assoc_type": {"assoc_type"}, "const": {"assoc_const", "const"}}


class _Analyser:
    def __init__(self, model: Model, graph: CodeGraph, crates: list[Crate], documents: dict[str, Document]):
        self.model = model
        self.graph = graph
        self.items = graph.items
        self.crates = {c.name: c for c in crates}
        self.documents = documents
        self.design = documents.get(model.design)
        self.findings: list[Finding] = []
        self.owner: dict[str, str] = {}
        self.interface_of: dict[str, str] = {}
        self.interface_items: dict[str, list[str]] = defaultdict(list)
        self.external_nodes: dict[str, str] = {}
        self.auto_nodes: list[dict] = []
        self.uses: dict[tuple[str, str], dict] = {}
        self.specs: dict[str, list[dict]] = {}
        self.doc_matches: dict[int, str | None] = {}

    def add(self, rule: str, message: str, subjects: list[str], evidence: list[dict] | None = None, severity: str | None = None) -> None:
        self.findings.append(Finding(rule, severity or RULES[rule][0], message, subjects, evidence or []))

    # -- sections ----------------------------------------------------------------------------
    def section(self, reference: str) -> Section | None:
        return find_section(self.documents, reference)

    def row(self, reference: str) -> tuple[list[str], list[str]] | None:
        return find_row(self.documents, reference)

    def check_references(self) -> None:
        for node in self.model.nodes.values():
            if node.doc and self.section(node.doc) is None:
                self.add("model", f"node {node.id}: doc `{node.doc}` names no heading", [node.id])
            if node.row and self.row(node.row) is None:
                self.add("model", f"node {node.id}: row `{node.row}` names no table row", [node.id])
        for interface in self.model.interfaces.values():
            for reference in interface.doc:
                if self.section(reference) is None:
                    self.add("model", f"interface {interface.id}: doc `{reference}` names no heading", [f"if:{interface.id}"])

    # -- ownership ---------------------------------------------------------------------------
    def assign_owners(self) -> None:
        claims: list[tuple[str, str]] = []  # (item id prefix, node)
        for node in self.model.nodes.values():
            for claim in node.code:
                crate, _, module = claim.partition("/")
                if crate not in self.crates:
                    self.add("model", f"node {node.id}: code `{claim}` names no crate of the workspace", [node.id])
                    continue
                prefix = crate + ("::" + module.replace("/", "::") if module else "")
                if prefix not in self.items:
                    self.add("model", f"node {node.id}: code `{claim}` names no module", [node.id])
                    continue
                claims.append((prefix, node.id))
        claims.sort(key=lambda c: -len(c[0]))
        claimed_crates = {prefix.split("::")[0] for prefix, _ in claims}
        for crate in self.crates:
            if crate not in claimed_crates:
                self.add("unclaimed-crate", f"crate {crate} belongs to no node", [])
        for item in self.items.values():
            for prefix, node in claims:
                if item.id == prefix or item.id.startswith(prefix + "::"):
                    self.owner[item.id] = node
                    break
            else:
                # A test, bench or example target of a crate a node claims.
                root = item.crate
                for prefix, node in claims:
                    if prefix == root:
                        self.owner[item.id] = node
                        break

        for node in self.model.nodes.values():
            for package in node.packages:
                self.external_nodes[package] = node.id
        collector = next((n.id for n in self.model.nodes.values() if n.collect_externals), None)
        packages = sorted({ref.target.split("::")[0][4:] for ref in self.graph.refs if ref.target.startswith("ext:")})
        for package in packages:
            if package in self.external_nodes or package == "std" or collector is None:
                continue
            node_id = f"ext-{package}"
            self.external_nodes[package] = node_id
            self.auto_nodes.append({"id": node_id, "parent": collector, "name": package, "kind": "library", "status": "external", "auto": True})

    # -- interfaces --------------------------------------------------------------------------
    def resolve_interfaces(self) -> None:
        by_path: dict[str, list[Item]] = defaultdict(list)
        for item in self.items.values():
            if item.api and item.kind in TOP_KINDS:
                for path in item.api_paths:
                    by_path[path].append(item)
        claim: dict[str, tuple[int, str]] = {}  # item -> (precedence, interface)
        for interface in self.model.interfaces.values():
            selected: list[tuple[Item, int]] = []
            for selector in interface.items:
                if selector.endswith("::*"):
                    prefix = selector[:-1]
                    found = [
                        item for path, items in by_path.items() if path.startswith(prefix) for item in items
                        if path.split("::")[0] == item.crate.replace("-", "_")
                    ]
                    precedence = 1
                else:
                    found = list(by_path.get(selector, []))
                    precedence = 2
                found = [item for item in found if not any(item.id == e or (item.api_paths and item.api_paths[0] == e) for e in interface.exclude)]
                if not found:
                    self.add("selector-empty", f"interface {interface.id}: `{selector}` selects no public item", [f"if:{interface.id}"])
                selected += [(item, precedence) for item in found]
            for item, precedence in selected:
                previous = claim.get(item.id)
                if previous is None or precedence > previous[0]:
                    claim[item.id] = (precedence, interface.id)
                elif precedence == previous[0] and previous[1] != interface.id:
                    self.add(
                        "interface-overlap",
                        f"{_label(item)} is selected by interfaces {previous[1]} and {interface.id}",
                        [f"code:{item.id}", f"if:{previous[1]}", f"if:{interface.id}"],
                    )
        for item_id, (_, interface_id) in claim.items():
            self.interface_of[item_id] = interface_id
            self.interface_items[interface_id].append(item_id)
        for interface_id, item_ids in self.interface_items.items():
            owner = self.model.interfaces[interface_id].owner
            owner_boundary = self.model.boundary_of(owner) or owner
            for item_id in item_ids:
                node = self.owner.get(item_id)
                if node and not self.model.within(node, owner_boundary) and not self.model.within(node, owner):
                    self.add(
                        "interface-foreign",
                        f"interface {interface_id} lists {_label(self.items[item_id])}, whose code belongs to node {node}",
                        [f"if:{interface_id}", f"code:{item_id}"],
                    )

    def interface_for(self, item_id: str) -> str | None:
        top = _top(item_id, self.items)
        return self.interface_of.get(top)

    # -- uses between parts ------------------------------------------------------------------
    def check_uses(self) -> None:
        undeclared: dict[tuple[str, str], dict[str, list[dict]]] = defaultdict(lambda: defaultdict(list))
        forbidden: dict[tuple[str, str], list[dict]] = defaultdict(list)
        packages_used: dict[tuple[str, str], list[dict]] = defaultdict(list)
        for ref in self.graph.refs:
            source = self.items.get(ref.source)
            if source is None or source.test:
                continue
            source_node = self.owner.get(ref.source)
            if source_node is None:
                continue
            if ref.target.startswith("ext:"):
                package = ref.target.split("::")[0][4:]
                for node_id in [source_node, *self.model.ancestors(source_node)]:
                    if package in self.model.nodes[node_id].must_not_use_packages:
                        packages_used[(node_id, package)].append(self._evidence(ref))
                continue
            target = self.items.get(ref.target)
            if target is None or target.test:
                continue
            target_node = self.owner.get(ref.target)
            if target_node is None:
                continue
            for node_id in [source_node, *self.model.ancestors(source_node)]:
                for other in self.model.nodes[node_id].must_not_depend:
                    if self.model.within(target_node, other) and not self.model.within(source_node, other):
                        forbidden[(node_id, other)].append(self._evidence(ref))
            a, b = self.model.boundary_of(source_node), self.model.boundary_of(target_node)
            if a is None or b is None or a == b:
                continue
            if self.model.within(a, b) or self.model.within(b, a):
                continue
            interface_id = self.interface_for(ref.target)
            if interface_id:
                entry = self.uses.setdefault((a, interface_id), {"count": 0, "items": defaultdict(int)})
                entry["count"] += ref.count
                entry["items"][_top(ref.target, self.items)] += ref.count
            else:
                undeclared[(a, b)][_top(ref.target, self.items)].append(self._evidence(ref))
        for (a, b), targets in sorted(undeclared.items()):
            names = ", ".join(_label(self.items[t]) for t in sorted(targets)[:8])
            more = f" and {len(targets) - 8} more" if len(targets) > 8 else ""
            evidence = [e for t in sorted(targets) for e in targets[t]]
            self.add(
                "undeclared-use",
                f"{self._name(a)} uses {len(targets)} item(s) of {self._name(b)} that are in no interface of it: {names}{more}",
                [a, b, *[f"code:{t}" for t in sorted(targets)]],
                evidence,
            )
        for (node_id, other), evidence in sorted(forbidden.items()):
            self.add(
                "forbidden-dependency",
                f"{self._name(node_id)} must not depend on {self._name(other)}, and its code uses it {len(evidence)} time(s)",
                [node_id, other],
                evidence,
            )
        for (node_id, package), evidence in sorted(packages_used.items()):
            self.add(
                "forbidden-dependency",
                f"{self._name(node_id)} must not use the crate {package}, and its code does {len(evidence)} time(s)",
                [node_id],
                evidence,
            )
        self.check_cargo_rules()

    def check_cargo_rules(self) -> None:
        crate_node = {}
        for node in self.model.nodes.values():
            for claim in node.code:
                if "/" not in claim:
                    crate_node[claim] = node.id
        for crate_name, node_id in crate_node.items():
            crate = self.crates.get(crate_name)
            if crate is None:
                continue
            for dependency in crate.dependencies:
                if dependency.kind != "normal":
                    continue
                how = f"optional, behind feature {', '.join(dependency.features) or '?'}" if dependency.optional else "always"
                for rule_node in [node_id, *self.model.ancestors(node_id)]:
                    rules = self.model.nodes[rule_node]
                    target_node = crate_node.get(dependency.name)
                    for other in rules.must_not_depend:
                        if target_node and self.model.within(target_node, other) and not self.model.within(node_id, other):
                            self.add(
                                "forbidden-dependency",
                                f"crate {crate_name} depends on {dependency.name} ({how}), and {self._name(rule_node)} must not depend on {self._name(other)}",
                                [node_id, other],
                                [{"file": f"{crate.directory}/Cargo.toml", "line": 0}],
                            )
                    if dependency.name in rules.must_not_use_packages:
                        self.add(
                            "forbidden-dependency",
                            f"crate {crate_name} depends on {dependency.name} ({how}), which {self._name(rule_node)} must not use",
                            [node_id],
                            [{"file": f"{crate.directory}/Cargo.toml", "line": 0}],
                            severity="error" if not dependency.optional else "warning",
                        )

    def check_cycles(self) -> None:
        graph: dict[str, set[str]] = defaultdict(set)
        for (consumer, interface_id) in self.uses:
            provider = self.model.boundary_of(self.model.interfaces[interface_id].owner)
            if provider and provider != consumer:
                graph[consumer].add(provider)
        for finding in self.findings:
            if finding.rule == "undeclared-use":
                graph[finding.subjects[0]].add(finding.subjects[1])
        index, low, on_stack, stack, components = {}, {}, set(), [], []
        counter = [0]

        def visit(node: str) -> None:
            index[node] = low[node] = counter[0]
            counter[0] += 1
            stack.append(node)
            on_stack.add(node)
            for successor in graph[node]:
                if successor not in index:
                    visit(successor)
                    low[node] = min(low[node], low[successor])
                elif successor in on_stack:
                    low[node] = min(low[node], index[successor])
            if low[node] == index[node]:
                component = []
                while True:
                    top = stack.pop()
                    on_stack.discard(top)
                    component.append(top)
                    if top == node:
                        break
                if len(component) > 1:
                    components.append(sorted(component))

        for node in list(graph):
            if node not in index:
                visit(node)
        for component in components:
            self.add("cycle", "These parts depend on each other: " + ", ".join(self._name(n) for n in component), component)

    def check_leaks(self) -> None:
        refs_by_source: dict[str, list] = defaultdict(list)
        for ref in self.graph.refs:
            if ref.kind == "sig":
                refs_by_source[ref.source].append(ref)
        allowed = set(self.model.allow_external) | {"std"}
        for interface_id, item_ids in self.interface_items.items():
            leaks: dict[str, list[dict]] = defaultdict(list)
            for item_id in item_ids:
                sources = [item_id] + [
                    i.id for i in self.items.values()
                    if i.parent == item_id and i.kind in MEMBER_KINDS and i.api
                ]
                for source in sources:
                    for ref in refs_by_source.get(source, []):
                        if ref.target.startswith("ext:"):
                            package = ref.target.split("::")[0][4:]
                            if ref.target.endswith("!"):
                                continue  # a derive or other macro, not a type the signature names
                            if package not in allowed and package not in self._own_packages():
                                leaks[ref.target].append(self._evidence(ref))
                            continue
                        target = self.items.get(ref.target)
                        if target is None or target.kind not in TOP_KINDS and target.kind not in MEMBER_KINDS:
                            continue
                        top = _top(ref.target, self.items)
                        if self.items[top].kind not in TOP_KINDS or self.items[top].test:
                            continue
                        if self.items[top].kind == "trait" and self.items[top].visibility == "pub" and not self.items[top].api:
                            continue  # a sealed trait: public, but nothing outside can name it
                        if top not in self.interface_of:
                            leaks[top].append(self._evidence(ref))
            for target, evidence in sorted(leaks.items()):
                if target.startswith("ext:"):
                    message = f"interface {interface_id} names the external type {target[4:]}"
                    subjects = [f"if:{interface_id}"]
                else:
                    message = f"interface {interface_id} names {_label(self.items[target])}, which is in no interface"
                    subjects = [f"if:{interface_id}", f"code:{target}"]
                self.add("interface-leak", message, subjects, evidence)

    def _own_packages(self) -> set[str]:
        return {name.replace("-", "_") for name in self.crates}

    def check_public_unused(self) -> None:
        used = {item for entry in self.uses.values() for item in entry["items"]}
        for finding in self.findings:
            if finding.rule == "undeclared-use":
                used |= {s[5:] for s in finding.subjects if s.startswith("code:")}
        by_boundary: dict[str, list[str]] = defaultdict(list)
        for item in self.items.values():
            if not item.api or item.kind not in TOP_KINDS or item.id in self.interface_of or item.id in used:
                continue
            node = self.owner.get(item.id)
            boundary = self.model.boundary_of(node) if node else None
            if boundary:
                by_boundary[boundary].append(item.id)
        for boundary, item_ids in sorted(by_boundary.items()):
            names = ", ".join(_label(self.items[i]) for i in sorted(item_ids)[:10])
            self.add(
                "public-unused",
                f"{self._name(boundary)} has {len(item_ids)} public item(s) in no interface that no other part uses: {names}",
                [boundary, *[f"code:{i}" for i in sorted(item_ids)]],
            )

    # -- the design document -----------------------------------------------------------------
    def interface_sections(self, interface_id: str) -> set[str]:
        out = set()
        if self.design is None:
            return out
        for reference in self.model.interfaces[interface_id].doc:
            section = self.section(reference)
            if section is None:
                continue
            out.add(section.id)
            for other in self.design.sections:
                if other.line > section.line and other.line <= section.end_line:
                    out.add(other.id)
        return out

    def match_doc_item(self, doc_item: DocItem) -> str | None:
        wanted = TYPE_KINDS if doc_item.kind in ("impl", "trait", "struct", "enum", "alias") else {doc_item.kind}
        candidates = [
            item for item in self.items.values()
            if item.name == doc_item.name and item.kind in wanted and not item.test and item.target == "lib"
            and (item.kind in TOP_KINDS)
        ]
        if not candidates:
            return None
        in_section = [
            item for item in candidates
            if item.id in self.interface_of and doc_item.section in self.interface_sections(self.interface_of[item.id])
        ]
        for pool in (in_section, [c for c in candidates if c.api], candidates):
            if pool:
                return sorted(pool, key=lambda i: i.id)[0].id
        return None

    def check_design(self) -> None:
        if self.design is None:
            return
        code_names = {item.name for item in self.items.values() if not item.test}
        for block in self.design.blocks:
            for name in block.settled:
                if name not in code_names:
                    self.add(
                        "settled-missing",
                        f"`{name}` is settled in *{block.section.split('#', 1)[1]}* but no item of the code has that name",
                        [f"sec:{block.section}"],
                        [{"file": self.design.path, "line": block.line, "doc": True}],
                    )
        settled = {name for block in self.design.blocks for name in block.settled}
        spec_by_item: dict[str, list[dict]] = defaultdict(list)
        for index, doc_item in enumerate(self.design.items):
            match = self.match_doc_item(doc_item)
            self.doc_matches[index] = match
            where = [{"file": self.design.path, "line": doc_item.line, "doc": True}]
            if match is None:
                severity = "error" if doc_item.name in settled else None
                self.add(
                    "doc-missing",
                    f"the design defines {doc_item.kind} `{doc_item.name}` (*{doc_item.section.split('#', 1)[1]}*), the code has no such item",
                    [f"sec:{doc_item.section}"],
                    where,
                    severity=severity,
                )
                continue
            entry = {"doc": index, "code": match, "members": []}
            spec_by_item[match].append(entry)
            code_item = self.items[match]
            if doc_item.kind == "fn":
                same = _key(doc_item.signature) == _key(_code_signature(code_item))
                entry["same"] = same
                if not same:
                    self.add(
                        "doc-differs",
                        f"`{doc_item.name}`: the design and the code differ",
                        [f"code:{match}"],
                        where + [self._item_evidence(code_item)],
                    )
                continue
            members = [i for i in self.items.values() if i.parent == match and i.kind in MEMBER_KINDS]
            by_name: dict[str, list[Item]] = defaultdict(list)
            for member in members:
                by_name[member.name].append(member)
            seen = set()
            for doc_member in doc_item.members:
                found = [m for m in by_name.get(doc_member.name, []) if m.kind in _MEMBER_MATCH.get(doc_member.kind, {m.kind})]
                if doc_item.kind == "impl" and doc_item.trait is None:
                    found = [m for m in found if not m.trait] or found
                row = {"name": doc_member.name, "kind": doc_member.kind, "doc": doc_member.signature, "line": doc_member.line}
                if not found:
                    row["status"] = "missing"
                    severity = "error" if doc_member.name in settled else None
                    self.add(
                        "doc-missing",
                        f"the design gives `{doc_item.name}` the {doc_member.kind} `{doc_member.name}`, the code has none",
                        [f"code:{match}"],
                        [{"file": self.design.path, "line": doc_member.line, "doc": True}],
                        severity=severity,
                    )
                else:
                    code_member = found[0]
                    seen.add(code_member.id)
                    row["code"] = code_member.id
                    row["code_signature"] = _code_signature(code_member)
                    if _key(doc_member.signature) == _key(_code_signature(code_member)):
                        row["status"] = "same"
                    else:
                        row["status"] = "differs"
                        self.add(
                            "doc-differs",
                            f"`{doc_item.name}::{doc_member.name}`: the design and the code differ",
                            [f"code:{code_member.id}"],
                            [{"file": self.design.path, "line": doc_member.line, "doc": True}, self._item_evidence(code_member)],
                        )
                entry["members"].append(row)
            for member in members:
                if member.id in seen or not member.api:
                    continue
                if doc_item.kind in ("struct", "enum") and member.kind in ("field", "variant"):
                    entry["members"].append({"name": member.name, "kind": member.kind, "code": member.id, "code_signature": _code_signature(member), "status": "not-in-doc"})
                    self.add(
                        "doc-incomplete",
                        f"`{doc_item.name}` has the {member.kind} `{member.name}` in the code, not in the design",
                        [f"code:{member.id}"],
                        [self._item_evidence(member), {"file": self.design.path, "line": doc_item.line, "doc": True}],
                    )
        # Members the design does not list, per interface type: shown in the spec, not a finding.
        for interface_id, item_ids in self.interface_items.items():
            rows = []
            for item_id in sorted(item_ids, key=lambda i: (self.items[i].file, self.items[i].line)):
                entries = spec_by_item.get(item_id, [])
                listed = {m.get("code") for e in entries for m in e["members"]}
                extra = [
                    {"name": m.name, "kind": m.kind, "code": m.id, "code_signature": _code_signature(m), "status": "not-in-doc"}
                    for m in self.items.values()
                    if m.parent == item_id and m.kind in MEMBER_KINDS and m.api and m.id not in listed
                    and not (m.trait and not m.trait.startswith(item_id.split("::")[0]))
                ]
                rows.append({"item": item_id, "entries": entries, "extra": extra})
            self.specs[interface_id] = rows

    def check_undesigned(self) -> None:
        if self.design is None:
            return
        designed = {self.doc_matches[i] for i in self.doc_matches if self.doc_matches[i]}
        for interface in self.model.interfaces.values():
            sections = [self.section(r) for r in interface.doc]
            todo = interface.status in ("todo", "planned") or any(s is not None and s.todo for s in sections)
            item_ids = self.interface_items.get(interface.id, [])
            if not interface.doc or todo:
                reason = "is a TODO in the design" if todo else "has no design section"
                self.add(
                    "no-design",
                    f"interface {interface.name} {reason}" + (f"; the code has {len(item_ids)} item(s) for it" if item_ids else ""),
                    [f"if:{interface.id}"],
                )
                continue
            missing = [i for i in item_ids if i not in designed]
            for item_id in sorted(missing, key=lambda i: (self.items[i].file, self.items[i].line)):
                self.add(
                    "undesigned",
                    f"{_label(self.items[item_id])} belongs to interface {interface.name}, the design defines it nowhere",
                    [f"code:{item_id}", f"if:{interface.id}"],
                    [self._item_evidence(self.items[item_id])],
                )

    # -- status ------------------------------------------------------------------------------
    def node_status(self) -> dict[str, str]:
        has_code = {node for node in self.owner.values()}
        out = {}
        for node in self.model.nodes.values():
            if node.status:
                out[node.id] = node.status
            elif node.id in has_code or node.code:
                out[node.id] = "built"
            elif node.kind in ("client", "hardware", "device", "data", "library"):
                out[node.id] = "external"
            else:
                out[node.id] = "built"
        # A container is planned when everything in it is.
        for node in sorted(self.model.nodes.values(), key=lambda n: -len(self.model.ancestors(n.id))):
            children = [c for c in self.model.nodes.values() if c.parent == node.id]
            if children and not node.status and not node.code and all(out[c.id] in ("planned", "todo") for c in children):
                out[node.id] = "planned"
        return out

    # -- helpers -----------------------------------------------------------------------------
    def _name(self, node_id: str) -> str:
        node = self.model.nodes.get(node_id)
        return node.name if node else node_id

    def _evidence(self, ref) -> dict:
        source = self.items[ref.source]
        return {"source": ref.source, "target": ref.target, "kind": ref.kind, "count": ref.count, "file": source.file, "line": ref.lines[0] if ref.lines else source.line}

    @staticmethod
    def _item_evidence(item: Item) -> dict:
        return {"file": item.file, "line": item.line, "code": item.id}


def _label(item: Item) -> str:
    parent = item.parent.split("::")[-1] if item.kind in MEMBER_KINDS and item.parent else ""
    return f"`{parent + '::' if parent else ''}{item.name}`"


def analyse(model: Model, graph: CodeGraph, crates: list[Crate], documents: dict[str, Document], stale: list[str]) -> Analysis:
    analyser = _Analyser(model, graph, crates, documents)
    analyser.check_references()
    analyser.assign_owners()
    analyser.resolve_interfaces()
    analyser.check_uses()
    analyser.check_cycles()
    analyser.check_leaks()
    analyser.check_design()
    analyser.check_undesigned()
    analyser.check_public_unused()
    for path in stale:
        analyser.add("stale-index", f"{path} changed while the code was indexed and is left out of the map; build again", [], [{"file": path, "line": 0}])
    return Analysis(
        owner=analyser.owner,
        interface_of=analyser.interface_of,
        interface_items=dict(analyser.interface_items),
        external_nodes=analyser.external_nodes,
        auto_nodes=analyser.auto_nodes,
        uses=analyser.uses,
        specs=analyser.specs,
        doc_matches=analyser.doc_matches,
        findings=analyser.findings,
        node_status=analyser.node_status(),
    )
