"""Reads a SCIP index without a protobuf library.

Field numbers are those of scip.proto (https://github.com/sourcegraph/scip/blob/main/scip.proto).
Only the fields the map uses are decoded.
"""

from __future__ import annotations

from dataclasses import dataclass, field

# scip.proto, SymbolRole
ROLE_DEFINITION = 1


def _varint(buf: bytes, i: int) -> tuple[int, int]:
    result = shift = 0
    while True:
        byte = buf[i]
        i += 1
        result |= (byte & 0x7F) << shift
        shift += 7
        if byte < 0x80:
            return result, i


def _fields(buf: bytes):
    """Yields (field number, wire type, value) for one message."""
    i, end = 0, len(buf)
    while i < end:
        key, i = _varint(buf, i)
        number, wire = key >> 3, key & 7
        if wire == 0:
            value, i = _varint(buf, i)
        elif wire == 2:
            length, i = _varint(buf, i)
            value = buf[i : i + length]
            i += length
        elif wire == 5:
            value, i = buf[i : i + 4], i + 4
        elif wire == 1:
            value, i = buf[i : i + 8], i + 8
        else:
            raise ValueError(f"unsupported protobuf wire type {wire}")
        yield number, wire, value


def _packed(buf: bytes) -> list[int]:
    out, i = [], 0
    while i < len(buf):
        value, i = _varint(buf, i)
        out.append(value)
    return out


@dataclass(frozen=True)
class Range:
    """Zero-based, end exclusive, as in SCIP."""

    start_line: int
    start_char: int
    end_line: int
    end_char: int

    @staticmethod
    def from_packed(values: list[int]) -> Range:
        if len(values) == 3:
            return Range(values[0], values[1], values[0], values[2])
        if len(values) == 4:
            return Range(*values)
        raise ValueError(f"a SCIP range has 3 or 4 elements, not {len(values)}")

    def contains(self, other: Range) -> bool:
        return (self.start_line, self.start_char) <= (other.start_line, other.start_char) and (
            other.end_line,
            other.end_char,
        ) <= (self.end_line, self.end_char)

    def size(self) -> tuple[int, int]:
        return (self.end_line - self.start_line, self.end_char - self.start_char)


@dataclass
class Occurrence:
    range: Range
    symbol: str
    roles: int
    enclosing: Range | None

    @property
    def is_definition(self) -> bool:
        return bool(self.roles & ROLE_DEFINITION)


@dataclass
class Relationship:
    symbol: str
    is_reference: bool
    is_implementation: bool
    is_type_definition: bool
    is_definition: bool


@dataclass
class SymbolInfo:
    symbol: str
    kind: int
    display_name: str
    documentation: list[str]
    signature: str
    enclosing_symbol: str
    relationships: list[Relationship] = field(default_factory=list)


@dataclass
class Document:
    path: str
    occurrences: list[Occurrence]
    symbols: list[SymbolInfo]


def _relationship(buf: bytes) -> Relationship:
    values = {1: "", 2: 0, 3: 0, 4: 0, 5: 0}
    for number, wire, value in _fields(buf):
        values[number] = value.decode() if wire == 2 else value
    return Relationship(values[1], bool(values[2]), bool(values[3]), bool(values[4]), bool(values[5]))


def _signature(buf: bytes) -> str:
    # signature_documentation is a Document; its `text` field (5) holds the signature.
    for number, _, value in _fields(buf):
        if number == 5:
            return value.decode()
    return ""


def _symbol_info(buf: bytes) -> SymbolInfo:
    info = SymbolInfo("", 0, "", [], "", "")
    for number, _, value in _fields(buf):
        if number == 1:
            info.symbol = value.decode()
        elif number == 3:
            info.documentation.append(value.decode())
        elif number == 4:
            info.relationships.append(_relationship(value))
        elif number == 5:
            info.kind = value
        elif number == 6:
            info.display_name = value.decode()
        elif number == 7:
            info.signature = _signature(value)
        elif number == 8:
            info.enclosing_symbol = value.decode()
    return info


def _occurrence(buf: bytes) -> Occurrence:
    range_, symbol, roles, enclosing = None, "", 0, None
    for number, _, value in _fields(buf):
        if number == 1:
            range_ = Range.from_packed(_packed(value))
        elif number == 2:
            symbol = value.decode()
        elif number == 3:
            roles = value
        elif number == 7:
            enclosing = Range.from_packed(_packed(value))
    if range_ is None:
        raise ValueError("a SCIP occurrence without a range")
    return Occurrence(range_, symbol, roles, enclosing)


def _document(buf: bytes) -> Document:
    doc = Document("", [], [])
    for number, _, value in _fields(buf):
        if number == 1:
            doc.path = value.decode()
        elif number == 2:
            doc.occurrences.append(_occurrence(value))
        elif number == 3:
            doc.symbols.append(_symbol_info(value))
    return doc


def read_index(data: bytes) -> list[Document]:
    return [_document(value) for number, _, value in _fields(data) if number == 2]


# --- Symbols -------------------------------------------------------------------------------------
# Grammar: https://github.com/sourcegraph/scip/blob/main/scip.proto, message Symbol.


@dataclass(frozen=True)
class Descriptor:
    name: str
    suffix: str  # namespace, type, term, method, type_parameter, parameter, meta, macro
    disambiguator: str = ""


@dataclass(frozen=True)
class Symbol:
    scheme: str
    manager: str
    package: str
    version: str
    descriptors: tuple[Descriptor, ...]

    @property
    def is_local(self) -> bool:
        return self.scheme == "local"


def _space_field(text: str, i: int) -> tuple[str, int]:
    """One space-terminated field; a double space stands for a space."""
    out = []
    while i < len(text):
        if text[i] == " ":
            if i + 1 < len(text) and text[i + 1] == " ":
                out.append(" ")
                i += 2
                continue
            return "".join(out), i + 1
        out.append(text[i])
        i += 1
    return "".join(out), i


def _identifier(text: str, i: int) -> tuple[str, int]:
    if text[i] == "`":
        out, i = [], i + 1
        while True:
            if text[i] == "`":
                if i + 1 < len(text) and text[i + 1] == "`":
                    out.append("`")
                    i += 2
                    continue
                return "".join(out), i + 1
            out.append(text[i])
            i += 1
    start = i
    while i < len(text) and (text[i].isalnum() or text[i] in "_+-$"):
        i += 1
    if start == i:
        raise ValueError(f"symbol: no identifier at {i} in {text!r}")
    return text[start:i], i


def parse_descriptors(text: str) -> tuple[Descriptor, ...]:
    out, i = [], 0
    while i < len(text):
        if text[i] == "[":
            name, i = _identifier(text, i + 1)
            if text[i] != "]":
                raise ValueError(f"symbol: expected ] at {i} in {text!r}")
            out.append(Descriptor(name, "type_parameter"))
            i += 1
            continue
        if text[i] == "(":
            name, i = _identifier(text, i + 1)
            if text[i] != ")":
                raise ValueError(f"symbol: expected ) at {i} in {text!r}")
            out.append(Descriptor(name, "parameter"))
            i += 1
            continue
        name, i = _identifier(text, i)
        mark = text[i] if i < len(text) else ""
        if mark == "/":
            out.append(Descriptor(name, "namespace"))
            i += 1
        elif mark == "#":
            out.append(Descriptor(name, "type"))
            i += 1
        elif mark == ".":
            out.append(Descriptor(name, "term"))
            i += 1
        elif mark == ":":
            out.append(Descriptor(name, "meta"))
            i += 1
        elif mark == "!":
            out.append(Descriptor(name, "macro"))
            i += 1
        elif mark == "(":
            close = text.index(")", i)
            disambiguator = text[i + 1 : close]
            if text[close + 1 : close + 2] != ".":
                raise ValueError(f"symbol: method without . in {text!r}")
            out.append(Descriptor(name, "method", disambiguator))
            i = close + 2
        else:
            raise ValueError(f"symbol: unexpected {mark!r} at {i} in {text!r}")
    return tuple(out)


def parse_symbol(text: str) -> Symbol:
    if text.startswith("local "):
        return Symbol("local", "", "", "", (Descriptor(text[6:], "term"),))
    scheme, i = _space_field(text, 0)
    manager, i = _space_field(text, i)
    package, i = _space_field(text, i)
    version, i = _space_field(text, i)
    return Symbol(scheme, manager, package, version, parse_descriptors(text[i:]))
