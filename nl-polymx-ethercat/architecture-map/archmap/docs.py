"""Reads a design document in Markdown: its sections, tables and the interfaces its Rust blocks define.

A Rust block defines an interface when it holds `impl`, `trait`, `struct`, `enum` or `pub fn`
items; its signatures are compared with the code. Other blocks are examples. A comment
`// Settled names: a, b, c.` marks names as settled; the rest of a block is provisional.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from pathlib import Path

from . import rustsrc


@dataclass
class Section:
    id: str  # <document key>#<title>
    document: str
    level: int
    number: str  # "13" of "## 13. The port"; empty without one
    title: str  # without its number
    todo: bool
    line: int  # 1-based
    end_line: int
    parent: str | None
    text: str  # the Markdown under the heading, up to the next heading of any level


@dataclass
class DocMember:
    kind: str  # fn, field, variant, assoc_type, const
    name: str
    signature: str  # normalised
    docs: str
    line: int


@dataclass
class DocItem:
    kind: str  # impl, trait, struct, enum, fn, alias, const
    name: str  # the type's name, or the function's
    trait: str | None  # `impl Trait for Type`
    signature: str
    docs: str
    members: list[DocMember]
    section: str
    block: int
    line: int


@dataclass
class Block:
    index: int
    section: str
    line: int  # of the opening fence
    code: str
    settled: list[str]
    provisional: bool
    defines: bool  # holds definitions rather than only an example


@dataclass
class Table:
    section: str
    line: int
    header: list[str]
    rows: list[list[str]]


@dataclass
class Document:
    key: str
    path: str
    title: str
    sections: list[Section]
    blocks: list[Block]
    items: list[DocItem]
    tables: list[Table]

    def section(self, title: str) -> Section | None:
        wanted = _norm_title(title)
        for section in self.sections:
            if _norm_title(section.title) == wanted:
                return section
        return None


def find_section(documents: dict[str, Document], reference: str | None) -> Section | None:
    """The section `<document key>#<heading>` names; a `/<row>` after the heading is ignored."""
    if not reference:
        return None
    key, _, rest = reference.partition("#")
    document = documents.get(key)
    return document.section(rest.split("/")[0]) if document else None


def find_row(documents: dict[str, Document], reference: str) -> tuple[list[str], list[str]] | None:
    """(header, cells) of the table row `<document key>#<heading>/<first cell>` names."""
    key, _, rest = reference.partition("#")
    title, _, row = rest.rpartition("/")
    document = documents.get(key)
    section = document.section(title) if document else None
    if section is None:
        return None
    for table in document.tables:
        if table.section == section.id:
            for cells in table.rows:
                if cells and re.sub(r"[`*]", "", cells[0]).strip().lower() == row.strip().lower():
                    return table.header, cells
    return None


def _norm_title(title: str) -> str:
    return re.sub(r"\s+", " ", title.strip().strip("*").strip()).lower()


_HEADING = re.compile(r"^(#{1,6})\s+(.*?)\s*#*\s*$")
_NUMBERED = re.compile(r"^(\d+(?:\.\d+)*)\.?\s+(.*)$")


def parse(key: str, path: Path) -> Document:
    lines = path.read_text().splitlines()
    sections: list[Section] = []
    stack: list[Section] = []
    blocks: list[Block] = []
    tables: list[Table] = []
    title = ""
    in_fence = False
    fence_lang = ""
    fence_start = 0
    fence_lines: list[str] = []
    current: Section | None = None
    i = 0
    while i < len(lines):
        line = lines[i]
        fence = re.match(r"^\s*(```+|~~~+)\s*(\S*)", line)
        if fence:
            if not in_fence:
                in_fence, fence_lang, fence_start, fence_lines = True, fence.group(2), i + 1, []
            else:
                in_fence = False
                if fence_lang == "rust":
                    code = "\n".join(fence_lines)
                    blocks.append(_block(len(blocks), current.id if current else "", fence_start, code))
            i += 1
            continue
        if in_fence:
            fence_lines.append(line)
            i += 1
            continue
        heading = _HEADING.match(line)
        if heading:
            level, text = len(heading.group(1)), heading.group(2)
            if level == 1 and not title:
                title = text
            numbered = _NUMBERED.match(text)
            number, name = (numbered.group(1), numbered.group(2)) if numbered else ("", text)
            todo = name.startswith("TODO")
            if todo:
                name = re.sub(r"^TODO:?\s*", "", name)
            while stack and stack[-1].level >= level:
                stack.pop()
            section = Section(
                id=f"{key}#{name}",
                document=key,
                level=level,
                number=number,
                title=name,
                todo=todo,
                line=i + 1,
                end_line=len(lines),
                parent=stack[-1].id if stack else None,
                text="",
            )
            if sections:
                sections[-1].end_line = i
            sections.append(section)
            stack.append(section)
            current = section
            i += 1
            continue
        if line.lstrip().startswith("|") and i + 1 < len(lines) and re.match(r"^\s*\|[\s:|-]+\|\s*$", lines[i + 1]):
            header = _cells(line)
            rows = []
            k = i + 2
            while k < len(lines) and lines[k].lstrip().startswith("|"):
                rows.append(_cells(lines[k]))
                k += 1
            tables.append(Table(current.id if current else "", i + 1, header, rows))
            i = k
            continue
        i += 1
    for section in sections:
        section.text = "\n".join(lines[section.line : section.end_line])
    # A section's range ends where its next sibling or a higher heading starts.
    for index, section in enumerate(sections):
        end = len(lines)
        for later in sections[index + 1 :]:
            if later.level <= section.level:
                end = later.line - 1
                break
        section.end_line = end
    items = [item for block in blocks if block.defines for item in _items(block)]
    return Document(key, str(path), title, sections, blocks, items, tables)


def _cells(line: str) -> list[str]:
    body = line.strip()
    if body.startswith("|"):
        body = body[1:]
    if body.endswith("|"):
        body = body[:-1]
    cells, current, in_code = [], [], False
    for c in body:
        if c == "`":
            in_code = not in_code
        if c == "|" and not in_code:
            cells.append("".join(current).strip())
            current = []
        else:
            current.append(c)
    cells.append("".join(current).strip())
    return cells


_SETTLED = re.compile(r"//\s*Settled names?:\s*(.*?)(?:\.\s+The rest.*|\.\s*$|$)")


def _block(index: int, section: str, line: int, code: str) -> Block:
    settled: list[str] = []
    provisional = False
    for comment in re.findall(r"//(?!/).*", code):
        found = _SETTLED.search(comment)
        if found:
            for name in re.split(r",\s*|\s+and\s+", found.group(1)):
                name = name.strip().strip("`")
                if name:
                    settled.append(name)
        if re.search(r"[Pp]rovisional", comment):
            provisional = True
    masked = rustsrc.mask(code)
    defines = bool(
        re.search(r"(?m)^\s*(pub\s+)?(impl\b|trait\s|struct\s|enum\s)|^\s*pub\s+(async\s+)?fn\s|^\s*pub\s+(type|const)\s", masked)
    )
    return Block(index, section, line, code, settled, provisional, defines)


def normalise(signature: str) -> str:
    text = re.sub(r"\s+", " ", signature).strip().rstrip(";").strip()
    text = re.sub(r"\s*([(<\[,:])\s*", r"\1 ", text)
    text = re.sub(r"\s*([)>\]])", r"\1", text)
    text = text.replace("( ", "(").replace("< ", "<").replace("[ ", "[").replace(": :", "::").replace(":: ", "::")
    text = re.sub(r",\s*([)>\]])", r"\1", text)
    text = re.sub(r"\s+", " ", text)
    return text.strip()


def _doc_comment_before(code: str, offset: int) -> str:
    """The `///` lines right above `offset`, attributes between them skipped."""
    lines = code[:offset].split("\n")[:-1]
    out = []
    for line in reversed(lines):
        stripped = line.strip()
        if stripped.startswith("///"):
            out.append(stripped[3:].strip())
        elif stripped.startswith("#["):
            continue
        else:
            break
    return "\n".join(reversed(out))


_ITEM = re.compile(
    r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|unsafe|const)\s+)*"
    r"(?P<kw>impl|trait|struct|enum|fn|type|const)\b"
)


def _items(block: Block) -> list[DocItem]:
    code = block.code
    masked = rustsrc.mask(code)
    index = rustsrc.LineIndex(code)
    out: list[DocItem] = []
    pos = 0
    while True:
        m = _ITEM.search(masked, pos)
        if not m:
            break
        start = m.start()
        while masked[start] in " \t":
            start += 1
        keyword = m.group("kw")
        is_pub = masked[start:].startswith("pub")
        line = block.line + 1 + index.position(start)[0]
        docs = _doc_comment_before(code, start)
        if keyword == "impl":
            brace = rustsrc.body_start(masked, m.end(), "{;")
            if brace is None:
                pos = m.end()
                continue
            header = masked[start:brace]
            trait, name = _impl_names(header)
            end = rustsrc.matching_brace(masked, brace) if masked[brace] == "{" else brace
            members = _members(code, masked, brace + 1, end, block, index)
            out.append(DocItem("impl", name, trait, normalise(header), docs, members, block.section, block.index, line))
            pos = end + 1
        elif keyword == "trait":
            brace = rustsrc.body_start(masked, m.end(), "{;")
            if brace is None:
                pos = m.end()
                continue
            header = masked[start:brace]
            name = re.match(r"\s*(\w+)", masked[m.end() :]).group(1)
            end = rustsrc.matching_brace(masked, brace) if masked[brace] == "{" else brace
            members = _members(code, masked, brace + 1, end, block, index)
            out.append(DocItem("trait", name, None, normalise(header), docs, members, block.section, block.index, line))
            pos = end + 1
        elif keyword in ("struct", "enum"):
            name = re.match(r"\s*(\w+)", masked[m.end() :]).group(1)
            stop = rustsrc.body_start(masked, m.end(), "{;(")
            if stop is None:
                pos = m.end()
                continue
            header = masked[start:stop]
            members: list[DocMember] = []
            if masked[stop] in "{(":
                end = rustsrc.matching_brace(masked, stop)
                members = _fields(code, masked, stop + 1, end, block, index, "variant" if keyword == "enum" else "field", masked[stop] == "(")
                after = end + 1
            else:
                after = stop + 1
            out.append(DocItem(keyword, name, None, normalise(header), docs, members, block.section, block.index, line))
            pos = after
        elif keyword == "fn":
            stop = rustsrc.body_start(masked, m.end(), "{;")
            if stop is None:
                pos = m.end()
                continue
            name = re.match(r"\s*(\w+)", masked[m.end() :]).group(1)
            end = rustsrc.matching_brace(masked, stop) if masked[stop] == "{" else stop
            if is_pub:
                out.append(DocItem("fn", name, None, normalise(masked[start:stop]), docs, [], block.section, block.index, line))
            pos = end + 1
        else:  # type, const
            stop = masked.find(";", m.end())
            if stop < 0:
                break
            name = re.match(r"\s*(\w+)", masked[m.end() :])
            if is_pub and name:
                kind = "alias" if keyword == "type" else "const"
                out.append(DocItem(kind, name.group(1), None, normalise(masked[start:stop]), docs, [], block.section, block.index, line))
            pos = stop + 1
    return out


def _impl_names(header: str) -> tuple[str | None, str]:
    text = re.sub(r"^\s*(unsafe\s+)?impl\s*", "", header)
    if text.startswith("<"):
        depth = 0
        for k, c in enumerate(text):
            if c == "<":
                depth += 1
            elif c == ">" and text[k - 1] != "-":
                depth -= 1
                if depth == 0:
                    text = text[k + 1 :]
                    break
    parts = re.split(r"\s+for\s+", text.strip(), maxsplit=1)

    def name_of(part: str) -> str:
        found = re.match(r"\s*(?:dyn\s+|&\s*(?:mut\s+)?)?((?:\w+::)*)(\w+)", part)
        return found.group(2) if found else part.strip()

    if len(parts) == 2:
        return name_of(parts[0]), name_of(parts[1])
    return None, name_of(parts[0])


def _members(code: str, masked: str, start: int, end: int, block: Block, index: rustsrc.LineIndex) -> list[DocMember]:
    out = []
    pattern = re.compile(
        r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|unsafe|const)\s+)*(?P<kw>fn|type|const)\s+(?P<name>\w+)"
    )
    pos = start
    while True:
        m = pattern.search(masked, pos, end)
        if not m:
            break
        item_start = m.start()
        while masked[item_start] in " \t":
            item_start += 1
        line = block.line + 1 + index.position(item_start)[0]
        docs = _doc_comment_before(code, item_start)
        if m.group("kw") == "fn":
            stop = rustsrc.body_start(masked, m.end(), "{;")
            if stop is None or stop > end:
                stop = end
            signature = masked[item_start:stop]
            out.append(DocMember("fn", m.group("name"), normalise(signature), docs, line))
            pos = (rustsrc.matching_brace(masked, stop) + 1) if masked[stop] == "{" else stop + 1
        else:
            stop = masked.find(";", m.end(), end)
            stop = end if stop < 0 else stop
            kind = "assoc_type" if m.group("kw") == "type" else "const"
            out.append(DocMember(kind, m.group("name"), normalise(masked[item_start:stop]), docs, line))
            pos = stop + 1
    return out


def _fields(code: str, masked: str, start: int, end: int, block: Block, index: rustsrc.LineIndex, kind: str, tuple_: bool) -> list[DocMember]:
    out = []
    for position, (a, b) in enumerate(rustsrc.split_top(masked, start, end)):
        text = masked[a:b]
        stripped = re.sub(r"#\[[^\]]*\]", "", text).strip()
        if not stripped:
            continue
        offset = a + (len(text) - len(text.lstrip()))
        line = block.line + 1 + index.position(offset)[0]
        docs = _doc_comment_before(code, offset)
        if tuple_:
            name = str(position)
        else:
            found = re.match(r"(?:pub(?:\([^)]*\))?\s+)?(\w+)", stripped)
            if not found:
                continue
            name = found.group(1)
        out.append(DocMember(kind, name, normalise(stripped), docs, line))
    return out
