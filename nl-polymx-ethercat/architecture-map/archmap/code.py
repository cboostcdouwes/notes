"""The code graph of a Cargo workspace, from a rust-analyzer SCIP index and the sources.

Items are modules, types, functions, constants, macros and the members of types (fields,
variants, methods, associated items). Code nested in a function body belongs to that function.
A reference is attributed to the innermost item whose source range holds it, and classed by where
it stands in that item:

- sig: in a signature (a field's type, a function's parameters and result, a trait's methods)
- body: in a function's body or a constant's value
- impl: in the header of an `impl` block, `impl Trait for Type`
- module: outside every item, such as a `use` statement; kept only to find re-exports
"""

from __future__ import annotations

import re
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from pathlib import Path

from . import rustsrc
from .scip import Document, Occurrence, Range, Symbol, SymbolInfo, parse_symbol

# scip.proto, SymbolInformation.Kind, as rust-analyzer emits them.
_KINDS = {
    3: "assoc_type",
    8: "const",
    11: "enum",
    12: "variant",
    15: "field",
    17: "fn",
    25: "macro",
    26: "method",
    29: "module",
    49: "struct",
    53: "trait",
    55: "alias",
    70: "method",
    80: "method",
    82: "static",
    83: "union",
}
TYPE_KINDS = {"struct", "enum", "trait", "alias", "union"}
MEMBER_KINDS = {"field", "variant", "method", "assoc_type", "assoc_const"}
BODY_KINDS = {"fn", "method", "const", "static", "assoc_const"}
STD_PACKAGES = {"std", "core", "alloc", "proc_macro", "test"}


@dataclass
class Item:
    id: str
    crate: str
    target: str  # lib, test:<name>, bin:<name>, example:<name>
    kind: str
    name: str
    parent: str | None
    visibility: str  # pub, crate, private
    signature: str
    docs: str
    file: str
    line: int  # 1-based, the name
    start_line: int  # 1-based, the whole item with its docs
    end_line: int
    test: bool  # in a test target or a #[cfg(test)] module
    trait: str | None = None  # a method of a trait impl: the trait's item id or external name
    source: str = ""  # the declaration as written: up to a body, without attributes or comments
    api: bool = False
    api_paths: list[str] = field(default_factory=list)
    symbol: str = ""


@dataclass
class Ref:
    source: str
    target: str  # item id, or ext:<package>::<path>
    kind: str  # sig, body, impl
    count: int
    lines: list[int]


@dataclass
class Implementation:
    type: str  # item id
    trait: str  # item id, or ext:<package>::<path>
    file: str
    line: int


@dataclass
class CodeGraph:
    items: dict[str, Item]
    refs: list[Ref]
    implementations: list[Implementation]
    files: dict[str, str]  # path -> text
    notes: list[str]  # what could not be read


def rust_name(package: str) -> str:
    return package.replace("-", "_")


def _target_and_path(symbol: Symbol) -> tuple[str, list]:
    descriptors = list(symbol.descriptors)
    if not descriptors:
        return "lib", []
    root = descriptors[0]
    if root.name == "lib" and root.suffix == "namespace":
        return "lib", descriptors[1:]
    if root.name in ("test", "bin", "example", "bench") and root.suffix == "namespace":
        if len(descriptors) == 1:
            return "", []
        return f"{root.name}:{descriptors[1].name}", descriptors[2:]
    return "lib", descriptors


def external_name(symbol: Symbol) -> str:
    """`ext:<package>::<path>` up to the first type or function; a macro's name ends with `!`.

    A path that names only modules ends with `::`."""
    package = "std" if symbol.package in STD_PACKAGES else symbol.package
    _, path = _target_and_path(symbol)
    names = []
    for descriptor in path:
        if descriptor.suffix in ("type_parameter", "parameter"):
            break
        if descriptor.name == "impl":
            break
        if descriptor.suffix in ("meta", "macro"):
            names.append(descriptor.name + "!")
            break
        names.append(descriptor.name)
        if descriptor.suffix in ("type", "method", "term"):
            break
    else:
        names.append("")
    return f"ext:{rust_name(package)}::" + "::".join(names)


def _strip_generics(name: str) -> str:
    return re.split(r"[<\[ ]", name, maxsplit=1)[0]


class _Builder:
    def __init__(self, root: Path, documents: list[Document], crates: dict[str, str]):
        """`crates`: package name -> its directory, relative to `root`."""
        self.root = root
        self.documents = documents
        self.crates = crates
        self.items: dict[str, Item] = {}
        self.by_symbol: dict[str, str] = {}
        self.notes: list[str] = []
        self.files: dict[str, str] = {}
        self.masked: dict[str, str] = {}
        self.lines: dict[str, rustsrc.LineIndex] = {}
        self.impls: dict[str, list[rustsrc.ImplBlock]] = {}
        self.infos: dict[str, SymbolInfo] = {}
        self.defs: dict[str, tuple[str, Occurrence]] = {}
        self.parsed: dict[str, Symbol] = {}
        self.unknown_kinds: Counter = Counter()
        self.impl_items: dict[tuple[str, int], str] = {}

    # -- symbols -----------------------------------------------------------------------------
    def symbol(self, text: str) -> Symbol:
        parsed = self.parsed.get(text)
        if parsed is None:
            parsed = self.parsed[text] = parse_symbol(text)
        return parsed

    def is_workspace(self, symbol: Symbol) -> bool:
        return not symbol.is_local and symbol.package in self.crates

    # -- reading -----------------------------------------------------------------------------
    def read(self) -> None:
        for doc in self.documents:
            path = self.root / doc.path
            try:
                text = path.read_text()
            except OSError as error:
                self.notes.append(f"{doc.path}: not read ({error})")
                continue
            self.files[doc.path] = text
            masked = rustsrc.mask(text)
            self.masked[doc.path] = masked
            self.lines[doc.path] = rustsrc.LineIndex(text)
            self.impls[doc.path] = rustsrc.impl_blocks(masked)
            for info in doc.symbols:
                self.infos[info.symbol] = info
            for occurrence in doc.occurrences:
                if occurrence.is_definition and not occurrence.symbol.startswith("local"):
                    self.defs.setdefault(occurrence.symbol, (doc.path, occurrence))

    # -- items -------------------------------------------------------------------------------
    def _kind(self, info: SymbolInfo | None, descriptor) -> str | None:
        if info is not None and info.kind in _KINDS:
            return _KINDS[info.kind]
        if info is not None and info.kind:
            self.unknown_kinds[info.kind] += 1
        return {"namespace": "module", "method": "fn", "macro": "macro"}.get(descriptor.suffix)

    @staticmethod
    def _visibility(signature: str) -> str:
        signature = signature.lstrip()
        if signature.startswith("pub(") or signature.startswith("pub ("):
            return "crate"
        if signature.startswith("pub "):
            return "pub"
        return "private"

    def _offset(self, path: str, line: int, char: int) -> int:
        return self.lines[path].offset(line, char)

    def _impl_at(self, path: str, offset: int) -> rustsrc.ImplBlock | None:
        best = None
        for block in self.impls.get(path, []):
            if block.header_end < offset <= block.end and (best is None or block.start > best.start):
                best = block
        return best

    def _impl_header_symbols(self, doc: Document, block: rustsrc.ImplBlock) -> tuple[str | None, str | None]:
        """(self type symbol, trait symbol) of an impl block, from the references in its header."""
        masked = self.masked[doc.path]
        after_generics = block.start + 4
        k = after_generics
        while k < block.header_end and masked[k] in " \t\n":
            k += 1
        if k < block.header_end and masked[k] == "<":
            depth = 0
            while k < block.header_end:
                if masked[k] == "<":
                    depth += 1
                elif masked[k] == ">" and masked[k - 1] != "-":
                    depth -= 1
                    if depth == 0:
                        break
                k += 1
            after_generics = k + 1
        first_type = after_for = None
        for occurrence in doc.occurrences:
            offset = self._offset(doc.path, occurrence.range.start_line, occurrence.range.start_char)
            if not (after_generics <= offset < block.header_end):
                continue
            symbol = self.symbol(occurrence.symbol)
            if symbol.is_local or not symbol.descriptors:
                continue
            last = symbol.descriptors[-1]
            if last.suffix != "type" or last.name == "impl":
                continue
            if block.for_at is not None and offset > block.for_at:
                if after_for is None or offset < after_for[0]:
                    after_for = (offset, occurrence.symbol)
            elif first_type is None or offset < first_type[0]:
                first_type = (offset, occurrence.symbol)
        if block.for_at is None:
            return (first_type[1] if first_type else None), None
        return (after_for[1] if after_for else None), (first_type[1] if first_type else None)

    def _target_id(self, symbol_text: str) -> str | None:
        """The id of a referenced symbol: its item, or the item its body is in."""
        found = self.by_symbol.get(symbol_text)
        if found:
            return found
        symbol = self.symbol(symbol_text)
        if not self.is_workspace(symbol):
            return None
        # A symbol inside a body, or one whose definition is missing: its nearest known ancestor.
        descriptors = symbol.descriptors
        for cut in range(len(descriptors) - 1, 0, -1):
            prefix = Symbol(symbol.scheme, symbol.manager, symbol.package, symbol.version, descriptors[:cut])
            text = _format_symbol(prefix)
            if text in self.by_symbol:
                self.by_symbol[symbol_text] = self.by_symbol[text]
                return self.by_symbol[text]
        return None

    def build_items(self) -> None:
        # Modules and named items first; members of impl blocks need their owner type.
        pending_impl_members = []
        symbols = sorted(set(self.infos) | set(self.defs), key=lambda s: len(self.symbol(s).descriptors))
        for text in symbols:
            symbol = self.symbol(text)
            if not self.is_workspace(symbol):
                continue
            target, path = _target_and_path(symbol)
            if not target:
                continue
            crate_root = symbol.package if target == "lib" else f"{symbol.package}::{target}"
            if crate_root not in self.items:
                self._add_root(symbol.package, target, crate_root)
            if not path:
                self.by_symbol[text] = crate_root
                self._locate_root(self.items[crate_root], text)
                continue
            if any(d.suffix in ("type_parameter", "parameter", "meta") for d in path[-1:]) and not any(
                d.name == "impl" for d in path
            ):
                continue
            if any(d.name == "impl" and d.suffix == "type" for d in path):
                pending_impl_members.append(text)
                continue
            # Nested in a body: belongs to the enclosing item.
            if any(d.suffix in ("method", "term") for d in path[:-1]):
                continue
            if path[-1].suffix in ("type_parameter", "parameter", "meta"):
                continue
            parent_symbol = Symbol(symbol.scheme, symbol.manager, symbol.package, symbol.version, symbol.descriptors[:-1])
            parent_id = self.by_symbol.get(_format_symbol(parent_symbol), crate_root)
            self._add_item(text, symbol, target, path[-1], parent_id)
        for text in pending_impl_members:
            self._add_impl_member(text)

    def _add_root(self, package: str, target: str, item_id: str) -> None:
        self.items[item_id] = Item(
            id=item_id,
            crate=package,
            target=target,
            kind="crate" if target == "lib" else "target",
            name=package if target == "lib" else target,
            parent=None,
            visibility="pub",
            signature="",
            docs="",
            file="",
            line=0,
            start_line=0,
            end_line=0,
            test=target.startswith(("test:", "bench:", "example:")),
        )

    def _locate_root(self, root: Item, text: str) -> None:
        path, _, whole = self._location(text)
        if path and not root.file:
            root.file, root.start_line, root.end_line = path, whole.start_line + 1, whole.end_line + 1
            info = self.infos.get(text)
            root.docs = "\n\n".join(info.documentation) if info else ""

    def _location(self, text: str) -> tuple[str, Range | None, Range | None]:
        found = self.defs.get(text)
        if not found:
            return "", None, None
        path, occurrence = found
        return path, occurrence.range, occurrence.enclosing or occurrence.range

    def _add_item(self, text: str, symbol: Symbol, target: str, descriptor, parent_id: str) -> None:
        info = self.infos.get(text)
        kind = self._kind(info, descriptor)
        if kind is None:
            return
        parent = self.items.get(parent_id)
        if kind == "const" and parent is not None and parent.kind in TYPE_KINDS:
            kind = "assoc_const"
        if kind == "fn" and parent is not None and parent.kind in TYPE_KINDS:
            kind = "method"
        if kind == "module" and descriptor.suffix != "namespace":
            return
        item_id = f"{parent_id}::{descriptor.name}" + ("()" if kind in ("fn", "method") else "")
        if item_id in self.items:
            # A second symbol for one name, such as a tuple struct's constructor.
            self.by_symbol[text] = item_id
            return
        path, name_range, whole = self._location(text)
        signature = info.signature if info else ""
        test = bool(parent and parent.test)
        if kind == "module" and path and name_range is not None and not test:
            masked = self.masked.get(path, "")
            offset = self._offset(path, name_range.start_line, 0)
            test = rustsrc.cfg_test_before(masked, offset) if name_range.start_line else False
            if not test and parent is not None and parent.file:
                # `mod tests;` with its attribute in the parent's file.
                parent_masked = self.masked.get(parent.file, "")
                for m in re.finditer(rf"(?m)^[ \t]*(pub[^\n]*?\s)?mod\s+{re.escape(descriptor.name)}\s*;", parent_masked):
                    test = rustsrc.cfg_test_before(parent_masked, m.start())
        visibility = self._visibility(signature)
        if parent is not None and parent.kind in ("enum", "trait") or kind == "variant":
            visibility = "pub"
        if parent is not None and parent.kind == "variant":
            visibility = "pub"
        self.items[item_id] = Item(
            id=item_id,
            crate=parent.crate,
            target=target,
            kind=kind,
            name=descriptor.name,
            parent=parent_id,
            visibility=visibility,
            signature=signature,
            docs="\n\n".join(info.documentation) if info else "",
            file=path,
            line=name_range.start_line + 1 if name_range else 0,
            start_line=whole.start_line + 1 if whole else 0,
            end_line=whole.end_line + 1 if whole else 0,
            test=test or target.startswith(("test:", "bench:", "example:")),
            symbol=text,
        )
        self.by_symbol[text] = item_id

    def _add_impl_member(self, text: str) -> None:
        symbol = self.symbol(text)
        target, path = _target_and_path(symbol)
        impl_index = next(i for i, d in enumerate(path) if d.name == "impl" and d.suffix == "type")
        rest = path[impl_index + 1 :]
        params = [d.name for d in rest if d.suffix == "type_parameter"]
        members = [d for d in rest if d.suffix != "type_parameter"]
        if not members:
            return  # the impl block itself
        if any(d.suffix in ("method", "term") for d in members[:-1]):
            return  # nested in a body
        descriptor = members[-1]
        location, name_range, _ = self._location(text)
        owner_id = trait_name = None
        block = None
        if location and name_range is not None:
            block = self._impl_at(location, self._offset(location, name_range.start_line, name_range.start_char))
            doc = next((d for d in self.documents if d.path == location), None)
            if block is not None and doc is not None:
                self_symbol, trait_symbol = self._impl_header_symbols(doc, block)
                if self_symbol:
                    owner_id = self._target_id(self_symbol)
                if trait_symbol:
                    trait_name = self._target_id(trait_symbol) or external_name(self.symbol(trait_symbol))
        if owner_id is None and params:
            owner_id = self._type_by_name(symbol.package, target, _strip_generics(params[0]))
        if trait_name is None and len(params) > 1:
            trait_name = self._type_by_name(symbol.package, target, _strip_generics(params[1]), "trait") or (
                "ext:?::" + _strip_generics(params[1])
            )
        crate_root = symbol.package if target == "lib" else f"{symbol.package}::{target}"
        module_symbol = Symbol(
            symbol.scheme, symbol.manager, symbol.package, symbol.version, symbol.descriptors[: len(symbol.descriptors) - len(path) + impl_index]
        )
        module_id = self.by_symbol.get(_format_symbol(module_symbol), crate_root)
        here = self.crate_of_file(location) if location else symbol.package
        local_owner = (
            owner_id is not None and self.items[owner_id].kind in TYPE_KINDS and self.items[owner_id].crate == here
        )
        if local_owner:
            parent_id = owner_id
            prefix = f"<{trait_name.split('::')[-1]}>::" if trait_name else ""
        elif block is not None:
            # An impl for a type of another crate, or for any type: an item where it is written.
            parent_id = self._impl_item(location, block, module_id, here, target)
            prefix = ""
        else:
            parent_id = module_id
            prefix = f"<{params[0] if params else '?'}>::"
        info = self.infos.get(text)
        kind = self._kind(info, descriptor)
        if kind in ("fn",):
            kind = "method"
        if kind == "const":
            kind = "assoc_const"
        if kind is None:
            return
        item_id = f"{parent_id}::{prefix}{descriptor.name}" + ("()" if kind == "method" else "")
        if item_id in self.items:
            self.by_symbol[text] = item_id
            return
        _, name_range, whole = self._location(text)
        parent = self.items[parent_id]
        signature = info.signature if info else ""
        visibility = "pub" if trait_name else self._visibility(signature)
        self.items[item_id] = Item(
            id=item_id,
            crate=parent.crate,
            target=target,
            kind=kind,
            name=descriptor.name,
            parent=parent_id,
            visibility=visibility,
            signature=signature,
            # A trait impl's method carries the trait's documentation, not its own.
            docs="" if trait_name or info is None else "\n\n".join(info.documentation),
            file=location,
            line=name_range.start_line + 1 if name_range else 0,
            start_line=whole.start_line + 1 if whole else 0,
            end_line=whole.end_line + 1 if whole else 0,
            test=parent.test,
            trait=trait_name,
            symbol=text,
        )
        self.by_symbol[text] = item_id

    def crate_of_file(self, path: str) -> str | None:
        best = None
        for crate, directory in self.crates.items():
            if path.startswith(directory.rstrip("/") + "/") and (best is None or len(directory) > len(self.crates[best])):
                best = crate
        return best

    def _impl_item(self, path: str, block: rustsrc.ImplBlock, module_id: str, crate: str | None, target: str) -> str:
        """The item standing for an impl block whose self type is not a type of its own crate."""
        key = (path, block.start)
        if key in self.impl_items:
            return self.impl_items[key]
        header = re.sub(r"\s+", " ", self.files[path][block.start : block.header_end]).strip()
        module = self.items.get(module_id)
        if module is None or module.crate != crate:
            module_id = self._module_at(path, block.start) or module_id
            module = self.items[module_id]
        item_id = f"{module_id}::{{{header}}}"
        lines = self.lines[path]
        start, end = lines.position(block.start)[0], lines.position(block.end)[0]
        self.items[item_id] = Item(
            id=item_id,
            crate=module.crate,
            target=module.target,
            kind="impl",
            name=header,
            parent=module_id,
            visibility="pub",
            signature=header,
            docs="",
            file=path,
            line=start + 1,
            start_line=start + 1,
            end_line=end + 1,
            test=module.test,
        )
        self.impl_items[key] = item_id
        return item_id

    def _module_at(self, path: str, offset: int) -> str | None:
        line = self.lines[path].position(offset)[0] + 1
        best = None
        for item in self.items.values():
            if item.file == path and item.kind in ("module", "crate", "target") and item.start_line <= line <= item.end_line:
                if best is None or item.start_line >= best.start_line:
                    best = item
        return best.id if best else None

    def _type_by_name(self, package: str, target: str, name: str, kind: str | None = None) -> str | None:
        found = [
            item.id
            for item in self.items.values()
            if item.name == name and item.kind in TYPE_KINDS and (kind is None or item.kind == kind) and item.crate == package and item.target == target
        ]
        return found[0] if len(found) == 1 else None

    # -- references --------------------------------------------------------------------------
    def build_refs(self) -> tuple[list[Ref], list[Implementation], dict[str, list[tuple[int, int, str]]]]:
        counts: dict[tuple[str, str, str], list[int]] = defaultdict(list)
        implementations: dict[tuple[str, str], Implementation] = {}
        module_refs: dict[str, list[tuple[int, int, str]]] = defaultdict(list)
        items_by_file: dict[str, list[Item]] = defaultdict(list)
        for item in self.items.values():
            if item.file:
                items_by_file[item.file].append(item)
        for doc in self.documents:
            if doc.path not in self.files:
                continue
            masked, lines = self.masked[doc.path], self.lines[doc.path]
            line_count = len(lines.starts)
            owner: list[tuple[str, str] | None] = [None] * (line_count + 1)
            regions = []
            for item in items_by_file[doc.path]:
                if item.start_line and item.kind != "impl":
                    regions.append((item.start_line - 1, item.end_line - 1, item.id, "item"))
            for block in self.impls.get(doc.path, []):
                self_symbol, trait_symbol = self._impl_header_symbols(doc, block)
                type_id = self._target_id(self_symbol) if self_symbol else None
                start_line = lines.position(block.start)[0]
                header_line = lines.position(block.header_end)[0]
                end_line = lines.position(block.end)[0]
                region_id = self.impl_items.get((doc.path, block.start))
                if region_id is None and type_id and self.items[type_id].crate == self.crate_of_file(doc.path):
                    region_id = type_id
                if region_id is None and (type_id or trait_symbol):
                    module_id = self._module_at(doc.path, block.start)
                    if module_id:
                        region_id = self._impl_item(doc.path, block, module_id, self.items[module_id].crate, self.items[module_id].target)
                        items_by_file[doc.path].append(self.items[region_id])
                if region_id:
                    regions.append((start_line, end_line, region_id, "impl_body"))
                    regions.append((start_line, header_line, region_id, "impl_header"))
                if type_id:
                    if trait_symbol:
                        trait = self._target_id(trait_symbol) or external_name(self.symbol(trait_symbol))
                        implementations.setdefault(
                            (type_id, trait), Implementation(type_id, trait, doc.path, start_line + 1)
                        )
            regions.sort(key=lambda r: (-(r[1] - r[0]), r[3] == "impl_header"))
            for start, end, item_id, region in regions:
                for line in range(max(0, start), min(end, line_count) + 1):
                    owner[line] = (item_id, region)
            for occurrence in doc.occurrences:
                if occurrence.is_definition or occurrence.symbol.startswith("local"):
                    continue
                at_line = occurrence.range.start_line
                slot = owner[at_line] if at_line < len(owner) else None
                symbol = self.symbol(occurrence.symbol)
                if self.is_workspace(symbol):
                    target = self._target_id(occurrence.symbol)
                    if target is None:
                        continue
                    is_path = self.items[target].kind in ("module", "crate", "target")
                else:
                    if symbol.is_local or not symbol.descriptors:
                        continue
                    target = external_name(symbol)
                    is_path = target.endswith("::")
                offset = lines.offset(at_line, occurrence.range.start_char)
                if slot is None:
                    module_refs[doc.path].append((offset, lines.offset(at_line, occurrence.range.end_char), target))
                    continue
                source, region = slot
                source_item = self.items[source]
                if source_item.kind in ("module", "crate", "target"):
                    module_refs[doc.path].append((offset, lines.offset(at_line, occurrence.range.end_char), target))
                    continue
                if is_path or target == source or target.startswith(source + "::") or source.startswith(target + "::"):
                    continue
                if region == "impl_header":
                    kind = "impl"
                elif source_item.kind in BODY_KINDS:
                    kind = "body" if offset >= self._body_offset(source_item) else "sig"
                elif source_item.kind == "struct" and self._in_private_tuple_field(source_item, offset):
                    kind = "body"
                else:
                    kind = "sig"
                counts[(source, target, kind)].append(at_line + 1)
        refs = [Ref(s, t, k, len(v), sorted(set(v))[:20]) for (s, t, k), v in counts.items()]
        return refs, list(implementations.values()), module_refs

    def _in_private_tuple_field(self, item: Item, offset: int) -> bool:
        spans = getattr(item, "_private", None)
        if spans is None:
            spans = []
            _, name_range, _ = self._location(item.symbol)
            if name_range is not None:
                masked = self.masked[item.file]
                after = self._offset(item.file, name_range.end_line, name_range.end_char)
                stop = rustsrc.body_start(masked, after, "{;(")
                if stop is not None and masked[stop] == "(":
                    end = rustsrc.matching_brace(masked, stop)
                    for a, b in rustsrc.split_top(masked, stop + 1, end):
                        if not re.match(r"\s*(#\[[^\]]*\]\s*)*pub\b", masked[a:b]):
                            spans.append((a, b))
            item._private = spans  # type: ignore[attr-defined]
        return any(a <= offset < b for a, b in spans)

    def build_sources(self) -> None:
        for item in self.items.values():
            if not item.file or not item.symbol or item.kind in ("module", "crate", "target", "impl"):
                continue
            path, name_range, whole = self._location(item.symbol)
            if name_range is None or path not in self.masked:
                continue
            masked = self.masked[path]
            start = self._offset(path, whole.start_line, whole.start_char)
            name_end = self._offset(path, name_range.end_line, name_range.end_char)
            if item.kind in ("field", "variant"):
                end = self._offset(path, whole.end_line, whole.end_char)
            elif item.kind in ("const", "static", "assoc_const"):
                end = rustsrc.body_start(masked, name_end, "=;") or name_end
            elif item.kind in ("alias", "assoc_type"):
                end = rustsrc.body_start(masked, name_end, ";") or name_end
            else:
                end = rustsrc.body_start(masked, name_end, "{;") or name_end
            text = rustsrc.strip_attributes(masked[start:end])
            item.source = re.sub(r"\s+", " ", text).strip().rstrip(",;").strip()

    def _body_offset(self, item: Item) -> int:
        cached = getattr(item, "_body", None)
        if cached is not None:
            return cached
        _, name_range, _ = self._location(item.symbol)
        masked = self.masked[item.file]
        if name_range is None:
            body = 0
        else:
            after = self._offset(item.file, name_range.end_line, name_range.end_char)
            stops = "=;" if item.kind in ("const", "static", "assoc_const") else "{;"
            found = rustsrc.body_start(masked, after, stops)
            body = found if found is not None else len(masked)
        item._body = body  # type: ignore[attr-defined]
        return body

    # -- public API --------------------------------------------------------------------------
    def build_api(self, module_refs: dict[str, list[tuple[int, int, str]]]) -> None:
        children: dict[str, list[Item]] = defaultdict(list)
        for item in self.items.values():
            if item.parent:
                children[item.parent].append(item)
        api_modules: dict[str, str] = {}  # module id -> its public path
        for item in self.items.values():
            if item.kind == "crate":
                api_modules[item.id] = rust_name(item.crate)
        reexports: list[tuple[str, str, str, str | None]] = []  # (module, target, kind, alias)
        for path, refs in module_refs.items():
            masked = self.masked[path]
            spans = rustsrc.pub_use_spans(masked)
            if not spans:
                continue
            for start, end, target in refs:
                span = next((s for s in spans if s[0] <= start <= s[1]), None)
                if span is None:
                    continue
                module = self._module_of(path, start)
                if module is None:
                    continue
                after = masked[end : end + 40]
                if after.startswith("::"):
                    if after[2:].lstrip().startswith("*"):
                        reexports.append((module, target, "glob", None))
                    continue
                alias = re.match(r"\s+as\s+(\w+)", after)
                reexports.append((module, target, "item", alias.group(1) if alias else None))
        changed = True
        while changed:
            changed = False
            for module_id, path in list(api_modules.items()):
                for child in children[module_id]:
                    if child.kind == "module" and child.visibility == "pub" and child.id not in api_modules:
                        api_modules[child.id] = f"{path}::{child.name}"
                        changed = True
            for module_id, target, kind, alias in reexports:
                if module_id not in api_modules or target.startswith("ext:"):
                    continue
                target_item = self.items.get(target)
                if target_item is None:
                    continue
                if kind == "glob":
                    exposed = [c for c in children[target] if c.visibility == "pub"]
                    for child in exposed:
                        changed |= self._expose(child, f"{api_modules[module_id]}::{child.name}", api_modules)
                else:
                    changed |= self._expose(target_item, f"{api_modules[module_id]}::{alias or target_item.name}", api_modules)
            for module_id, path in list(api_modules.items()):
                for child in children[module_id]:
                    if child.kind != "module" and child.visibility == "pub":
                        changed |= self._expose(child, f"{path}::{child.name}", api_modules)
        # Members of public types.
        for item in sorted(self.items.values(), key=lambda i: i.id.count("::")):
            if item.kind not in MEMBER_KINDS or item.api:
                continue
            parent = self.items.get(item.parent or "")
            if parent is None or not parent.api:
                continue
            if parent.kind in ("enum", "trait", "variant") or item.trait or item.visibility == "pub":
                item.api = True

    def _expose(self, item: Item, path: str, api_modules: dict[str, str]) -> bool:
        if item.test:
            return False
        changed = False
        if item.kind == "module":
            if item.id not in api_modules:
                api_modules[item.id] = path
                changed = True
        if path not in item.api_paths:
            item.api_paths.append(path)
            changed = True
        if not item.api and item.kind != "module":
            # Owned by its own crate's API only when re-exported from its own crate.
            if path.split("::")[0] == rust_name(item.crate):
                item.api = True
                changed = True
        if item.kind == "module" and path.split("::")[0] == rust_name(item.crate):
            item.api = True
        return changed

    def _module_of(self, path: str, offset: int) -> str | None:
        line = self.lines[path].position(offset)[0] + 1
        best = None
        for item in self.items.values():
            if item.file == path and item.kind in ("module", "crate", "target") and item.start_line <= line <= item.end_line:
                if best is None or item.start_line >= best.start_line:
                    best = item
        if best is not None:
            return best.id
        return None


def _format_descriptor(d) -> str:
    name = d.name if re.fullmatch(r"[A-Za-z0-9_+\-$]+", d.name) else "`" + d.name.replace("`", "``") + "`"
    return {
        "namespace": f"{name}/",
        "type": f"{name}#",
        "term": f"{name}.",
        "meta": f"{name}:",
        "macro": f"{name}!",
        "method": f"{name}({d.disambiguator}).",
        "type_parameter": f"[{name}]",
        "parameter": f"({name})",
    }[d.suffix]


def _format_symbol(symbol: Symbol) -> str:
    def field_(text: str) -> str:
        return text.replace(" ", "  ")

    head = " ".join(field_(x) for x in (symbol.scheme, symbol.manager, symbol.package, symbol.version))
    return head + " " + "".join(_format_descriptor(d) for d in symbol.descriptors)


def build(root: Path, documents: list[Document], crates: dict[str, str]) -> CodeGraph:
    builder = _Builder(root, documents, crates)
    builder.read()
    builder.build_items()
    builder.build_sources()
    refs, implementations, module_refs = builder.build_refs()
    builder.build_api(module_refs)
    if builder.unknown_kinds:
        builder.notes.append(f"SCIP symbol kinds not mapped: {dict(builder.unknown_kinds)}")
    return CodeGraph(builder.items, refs, implementations, builder.files, builder.notes)
