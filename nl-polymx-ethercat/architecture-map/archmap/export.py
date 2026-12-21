"""The data the page draws: one JSON object, described in README.md (section *The data file*)."""

from __future__ import annotations

from collections import defaultdict

from .analysis import RULES, TOP_KINDS, Analysis, _code_signature
from .code import MEMBER_KINDS, CodeGraph, Item
from .docs import Document, find_row, find_section
from .model import Model
from .workspace import Crate

REF_KINDS = ["sig", "body", "impl"]


def _display_items(graph: CodeGraph, analysis: Analysis, model: Model) -> dict[str, str]:
    """Code item id -> the id of the node it is drawn in. Members are drawn inside their type."""
    items = graph.items
    sole_claim: dict[str, str] = {}
    for node in model.nodes.values():
        if len(node.code) == 1 and "/" in node.code[0]:
            crate, _, module = node.code[0].partition("/")
            sole_claim[crate + "::" + module.replace("/", "::")] = node.id
    parent_of: dict[str, str] = {}
    for item in items.values():
        if item.kind == "crate":
            continue
        if item.kind not in TOP_KINDS and item.kind not in ("module", "target"):
            continue
        if item.id in sole_claim:
            continue  # its node stands for it
        owner = analysis.owner.get(item.id)
        if owner is None:
            continue
        parent = items.get(item.parent or "")
        if item.kind == "target" or parent is None:
            parent_of[item.id] = owner
        elif parent.id in sole_claim:
            parent_of[item.id] = sole_claim[parent.id]
        elif parent.kind == "crate" or analysis.owner.get(parent.id) != owner:
            parent_of[item.id] = owner
        elif parent.kind in TOP_KINDS:
            # Nested in another item, such as an impl's associated type: drawn with that item.
            continue
        else:
            parent_of[item.id] = "code:" + parent.id
    return parent_of


def _status_of_interface(model: Model, interface_id: str, documents: dict[str, Document]) -> str:
    interface = model.interfaces[interface_id]
    if interface.status:
        return interface.status
    sections = [s for s in (find_section(documents, r) for r in interface.doc) if s]
    if not sections:
        return "undesigned"
    if any(s.todo for s in sections):
        return "todo"
    return "designed"


def build_data(
    model: Model,
    graph: CodeGraph,
    crates: list[Crate],
    documents: dict[str, Document],
    analysis: Analysis,
    meta: dict,
    changes: list[dict],
) -> dict:
    items = graph.items
    order = sorted(items, key=lambda i: (items[i].file, items[i].line, i))
    index = {item_id: n for n, item_id in enumerate(order)}
    interface_of_item: dict[str, str] = {}
    for interface_id, item_ids in analysis.interface_items.items():
        for item_id in item_ids:
            interface_of_item[item_id] = interface_id
    item_rows = []
    for item_id in order:
        item: Item = items[item_id]
        row = {
            "id": item.id,
            "k": item.kind,
            "n": item.name,
            "p": item.parent,
            "c": item.crate,
            "v": item.visibility,
        }
        signature = _code_signature(item)
        if signature:
            row["s"] = signature
        if item.signature and item.signature != signature and item.kind not in ("module",):
            row["ra"] = item.signature
        if item.docs:
            row["d"] = item.docs
        if item.file:
            row["f"], row["l"], row["a"], row["b"] = item.file, item.line, item.start_line, item.end_line
        if item.api:
            row["api"] = 1
            row["paths"] = item.api_paths
        if item.test:
            row["t"] = 1
        if item.trait:
            row["tr"] = item.trait
        if item.id in analysis.owner:
            row["o"] = analysis.owner[item.id]
        if item.id in interface_of_item:
            row["i"] = interface_of_item[item.id]
        item_rows.append(row)

    externals: list[str] = []
    external_index: dict[str, int] = {}
    refs = []
    for ref in graph.refs:
        if ref.source not in index:
            continue
        if ref.target.startswith("ext:"):
            if ref.target.startswith("ext:std::"):
                continue
            if ref.target not in external_index:
                external_index[ref.target] = len(externals)
                externals.append(ref.target)
            target = -1 - external_index[ref.target]
        elif ref.target in index:
            target = index[ref.target]
        else:
            continue
        refs.append([index[ref.source], target, REF_KINDS.index(ref.kind), ref.count, ref.lines[0] if ref.lines else 0])

    nodes = []
    status = analysis.node_status
    for node in sorted(model.nodes.values(), key=lambda n: n.order):
        nodes.append(
            {
                "id": node.id,
                "parent": node.parent,
                "kind": node.kind,
                "name": node.name,
                "status": status.get(node.id, "built"),
                "doc": _section_id(node.doc, documents),
                "row": node.row,
                "note": node.note,
                "code": node.code,
                "rules": {"must_not_depend": node.must_not_depend, "must_not_use_packages": node.must_not_use_packages},
                "packages": node.packages,
                "boundary": node.boundary,
                "role": node.role,
            }
        )
    for auto in analysis.auto_nodes:
        nodes.append({**auto, "doc": None, "row": None, "note": "", "code": [], "rules": {}, "packages": [auto["name"]], "boundary": False})
    for item_id, parent in _display_items(graph, analysis, model).items():
        nodes.append({"id": "code:" + item_id, "parent": parent, "kind": items[item_id].kind, "name": items[item_id].name, "item": index[item_id]})
    for name in externals:
        package = name.split("::")[0][4:]
        library = analysis.external_nodes.get(package)
        if library is None or name.endswith("!") or name.endswith("::"):
            continue
        nodes.append({"id": "x:" + name[4:], "parent": library, "kind": "external", "name": name[4:].split("::", 1)[-1], "ext": name})

    rows = {}
    for node in model.nodes.values():
        if node.row:
            found = find_row(documents, node.row)
            if found:
                rows[node.row] = {"header": found[0], "cells": found[1]}

    interfaces = []
    for interface in sorted(model.interfaces.values(), key=lambda i: i.order):
        item_ids = analysis.interface_items.get(interface.id, [])
        uses = [
            {"consumer": consumer, "count": entry["count"], "items": sorted(entry["items"].items(), key=lambda kv: -kv[1])}
            for (consumer, interface_id), entry in analysis.uses.items()
            if interface_id == interface.id
        ]
        designed = {analysis.doc_matches[i] for i in analysis.doc_matches if analysis.doc_matches[i]}
        interfaces.append(
            {
                "id": interface.id,
                "name": interface.name,
                "owner": interface.owner,
                "status": _status_of_interface(model, interface.id, documents),
                "items": sorted(item_ids, key=lambda i: index.get(i, 0)),
                "consumers": interface.consumers,
                "doc": [s for s in (_section_id(r, documents) for r in interface.doc) if s],
                "note": interface.note,
                "shared": interface.shared,
                "spec": analysis.specs.get(interface.id, []),
                "uses": sorted(uses, key=lambda u: -u["count"]),
                "designed": len([i for i in item_ids if i in designed]),
            }
        )

    sections = {}
    for document in documents.values():
        for section in document.sections:
            sections[section.id] = {
                "title": section.title,
                "number": section.number,
                "level": section.level,
                "todo": section.todo,
                "line": section.line,
                "end": section.end_line,
                "doc": document.key,
                "parent": section.parent,
                "text": section.text,
            }

    design = documents.get(model.design)
    doc_items = []
    if design is not None:
        for n, doc_item in enumerate(design.items):
            doc_items.append(
                {
                    "kind": doc_item.kind,
                    "name": doc_item.name,
                    "trait": doc_item.trait,
                    "signature": doc_item.signature,
                    "docs": doc_item.docs,
                    "section": doc_item.section,
                    "line": doc_item.line,
                    "members": [m.__dict__ for m in doc_item.members],
                    "code": analysis.doc_matches.get(n),
                }
            )

    implementations = [[index[i.type], index[i.trait] if i.trait in index else i.trait] for i in graph.implementations if i.type in index]

    return {
        "meta": {
            **meta,
            "title": model.title,
            "documents": {key: {"path": str(path), "title": documents[key].title} for key, path in model.documents.items() if key in documents},
            "design": model.design,
            "rules": {rule: {"severity": severity, "text": text} for rule, (severity, text) in RULES.items()},
            "refKinds": REF_KINDS,
            "notes": graph.notes,
        },
        "nodes": nodes,
        "items": item_rows,
        "refs": refs,
        "externals": externals,
        "implementations": implementations,
        "interfaces": interfaces,
        "flows": [{"from": f.source, "to": f.target, "label": f.label} for f in model.flows],
        "findings": [f.__dict__ for f in analysis.findings],
        "changes": changes,
        "sections": sections,
        "rows": rows,
        "docItems": doc_items,
        "files": graph.files,
    }


def _section_id(reference: str | None, documents: dict[str, Document]) -> str | None:
    section = find_section(documents, reference)
    return section.id if section else None


# --- The interface baseline ----------------------------------------------------------------------


def interface_snapshot(graph: CodeGraph, analysis: Analysis) -> dict[str, dict[str, str]]:
    """interface id -> {item or public member id: its signature}."""
    children: dict[str, list[Item]] = defaultdict(list)
    for item in graph.items.values():
        if item.parent:
            children[item.parent].append(item)
    out: dict[str, dict[str, str]] = {}
    for interface_id, item_ids in analysis.interface_items.items():
        entries = {}
        for item_id in item_ids:
            item = graph.items[item_id]
            entries[item_id] = _code_signature(item)
            for member in children[item_id]:
                if member.kind in MEMBER_KINDS and member.api:
                    entries[member.id] = _code_signature(member)
        out[interface_id] = dict(sorted(entries.items()))
    return dict(sorted(out.items()))


def compare_snapshots(before: dict[str, dict[str, str]], after: dict[str, dict[str, str]]) -> list[dict]:
    changes = []
    for interface_id in sorted(set(before) | set(after)):
        old, new = before.get(interface_id, {}), after.get(interface_id, {})
        for item_id in sorted(set(old) | set(new)):
            if item_id not in old:
                changes.append({"interface": interface_id, "id": item_id, "change": "added", "after": new[item_id]})
            elif item_id not in new:
                changes.append({"interface": interface_id, "id": item_id, "change": "removed", "before": old[item_id]})
            elif old[item_id] != new[item_id]:
                changes.append({"interface": interface_id, "id": item_id, "change": "changed", "before": old[item_id], "after": new[item_id]})
    return changes
