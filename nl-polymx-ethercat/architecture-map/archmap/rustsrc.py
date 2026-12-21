"""Just enough Rust lexing to find impl blocks, bodies and `pub use` statements in source text.

Every function works on a masked copy of the text: comments and the contents of string and
character literals are replaced by spaces, so positions stay those of the original.
"""

from __future__ import annotations

import re
from dataclasses import dataclass


def mask(text: str) -> str:
    out = list(text)
    i, n = 0, len(text)

    def blank(start: int, end: int) -> None:
        for k in range(start, end):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        c = text[i]
        if c == "/" and text.startswith("//", i):
            end = text.find("\n", i)
            end = n if end < 0 else end
            blank(i, end)
            i = end
        elif c == "/" and text.startswith("/*", i):
            depth, k = 1, i + 2
            while k < n and depth:
                if text.startswith("/*", k):
                    depth, k = depth + 1, k + 2
                elif text.startswith("*/", k):
                    depth, k = depth - 1, k + 2
                else:
                    k += 1
            blank(i, k)
            i = k
        elif c == "r" and re.match(r'r#*"', text[i : i + 260]) and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            hashes = re.match(r'r(#*)"', text[i:]).group(1)
            close = '"' + hashes
            start = i + 2 + len(hashes)
            end = text.find(close, start)
            end = n if end < 0 else end
            blank(start, end)
            i = end + len(close)
        elif c == "b" and text.startswith('b"', i) and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            i += 1
        elif c == '"':
            k = i + 1
            while k < n and text[k] != '"':
                k += 2 if text[k] == "\\" else 1
            blank(i + 1, k)
            i = k + 1
        elif c == "'":
            # A character literal, or a lifetime: 'a' or '\n' versus 'a.
            m = re.match(r"'(\\.[^']*|[^'\\])'", text[i : i + 12])
            if m:
                blank(i + 1, i + len(m.group(0)) - 1)
                i += len(m.group(0))
            else:
                i += 1
        else:
            i += 1
    return "".join(out)


class LineIndex:
    """Converts between (line, column) and offsets of one text."""

    def __init__(self, text: str):
        self.starts = [0]
        for m in re.finditer("\n", text):
            self.starts.append(m.end())

    def offset(self, line: int, char: int) -> int:
        return self.starts[line] + char

    def position(self, offset: int) -> tuple[int, int]:
        lo, hi = 0, len(self.starts) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if self.starts[mid] <= offset:
                lo = mid
            else:
                hi = mid - 1
        return lo, offset - self.starts[lo]


_OPEN = {"(": ")", "[": "]", "{": "}"}


def matching_brace(masked: str, open_at: int) -> int:
    """Offset of the bracket closing the one at `open_at`."""
    depth = 0
    for k in range(open_at, len(masked)):
        c = masked[k]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
            if depth == 0:
                return k
    return len(masked) - 1


def body_start(masked: str, after: int, stops: str = "{;") -> int | None:
    """First of `stops` at bracket and generics depth 0 from `after`, or None."""
    depth = angle = 0
    k, n = after, len(masked)
    while k < n:
        c = masked[k]
        if depth == 0 and angle == 0 and c in stops:
            # `=` in `==`, `=>`, `>=`, `<=`, `!=` is no stop.
            if c == "=" and (masked[k + 1 : k + 2] in ("=", ">") or masked[k - 1 : k] in "<>!="):
                k += 1
                continue
            return k
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif c == "<":
            angle += 1
        elif c == ">" and k > 0 and masked[k - 1] not in "-=":
            angle = max(0, angle - 1)
        elif depth == 0 and angle == 0 and c == "}":
            return None
        k += 1
    return None


@dataclass
class ImplBlock:
    start: int  # offset of `impl`
    header_end: int  # offset of its `{`
    end: int  # offset of its `}`
    for_at: int | None  # offset of ` for ` in the header, for a trait impl


_IMPL = re.compile(r"(?m)^[ \t]*(?:unsafe[ \t]+)?impl\b")


def impl_blocks(masked: str) -> list[ImplBlock]:
    out = []
    for m in _IMPL.finditer(masked):
        start = m.end() - 4
        brace = body_start(masked, start + 4, "{;")
        if brace is None or masked[brace] != "{":
            continue
        header = masked[start:brace]
        # ` for ` at generics depth 0 separates the trait from the self type.
        for_at, angle = None, 0
        for k, c in enumerate(header):
            if c == "<":
                angle += 1
            elif c == ">" and header[k - 1] != "-":
                angle -= 1
            elif angle == 0 and re.match(r"\sfor\s", header[k : k + 5]):
                for_at = start + k + 1
                break
        out.append(ImplBlock(start, brace, matching_brace(masked, brace), for_at))
    return out


_PUB_USE = re.compile(r"\bpub[ \t]+use\b")


def pub_use_spans(masked: str) -> list[tuple[int, int]]:
    """(start, end) offsets of every `pub use ...;`; `pub(crate) use` is not one."""
    out = []
    for m in _PUB_USE.finditer(masked):
        end = masked.find(";", m.end())
        if end > 0:
            out.append((m.start(), end))
    return out


def cfg_test_before(masked: str, offset: int) -> bool:
    """Whether the attributes right before `offset` include #[cfg(test)]."""
    head = masked[max(0, offset - 300) : offset]
    lines = head.rstrip().splitlines()
    for line in reversed(lines):
        stripped = line.strip()
        if not stripped:
            continue
        if stripped.startswith("#["):
            if re.match(r"#\[cfg\(test\)\]", stripped):
                return True
            continue
        return False
    return False


def split_top(masked: str, start: int, end: int) -> list[tuple[int, int]]:
    """(start, end) of each comma-separated part at bracket and generics depth 0."""
    parts, depth, angle, begin = [], 0, 0, start
    for k in range(start, end):
        c = masked[k]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "<":
            angle += 1
        elif c == ">" and masked[k - 1] not in "-=":
            angle -= 1
        elif c == "," and depth == 0 and angle == 0:
            parts.append((begin, k))
            begin = k + 1
    parts.append((begin, end))
    return parts


def strip_attributes(masked: str) -> str:
    """Removes `#[...]` and `#![...]` attributes."""
    out, k = [], 0
    while k < len(masked):
        if masked[k] == "#" and (masked.startswith("#[", k) or masked.startswith("#![", k)):
            open_at = masked.index("[", k)
            k = matching_brace(masked, open_at) + 1
            continue
        out.append(masked[k])
        k += 1
    return "".join(out)
