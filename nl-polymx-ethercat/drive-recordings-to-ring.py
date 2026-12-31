#!/usr/bin/env python3
"""Writes the drive recordings of 2026-12-30 in the form of a recording of the ring.

    drive-recordings-to-ring.py <drives-*.txt.gz>...

Beside `drives-<name>.txt.gz` and its `.toml` it writes `ring-<name>.txt.gz`, in the form the README
of `ethercat-bus-recorder` gives, and `ring-<name>.toml`, the machine file as the server reads it
now. The originals stay: they also hold the commands the drivers got (`apply`), which a recording of
the ring has no line for.

What such a file lacks beside a recording of the ring: the other devices, the state changes, the
devices' identities and the outcome of the exchanges, none of which the drives' recordings hold.
"""

import gzip
import re
import sys
import tomllib
from pathlib import Path


def listed(hexed: str) -> str:
    return "[" + ", ".join(re.findall("..", hexed)) + "]"


def answer(words: list[str], ok: str) -> str:
    match words:
        case ["ok", *_]:
            return f"Ok({ok})"
        case ["abort", code]:
            return f"Err(Abort({int(code, 16):02x}))"
    raise ValueError(f"no known answer: {words}")


def positions(machine: dict) -> dict[str, int]:
    """The ring position of each driver of a recording: `<model>#<how many of it came before>`."""
    counted: dict[str, int] = {}
    found = {}
    for device in sorted(machine["device"], key=lambda device: device["position"]):
        nth = counted.get(device["model"], 0)
        counted[device["model"]] = nth + 1
        found[f"{device['model']}#{nth}"] = device["position"]
    return found


def ring_lines(recorded, position: dict[str, int]) -> list[str]:
    start: list[str] = []
    # (period, inputs before outputs, position) of each image that differs from the last one.
    images: list[tuple[int, int, int, str]] = []
    last: dict[tuple[str, str], str] = {}
    period: dict[str, int] = {}
    for line in recorded:
        name, call, *words = line.split()
        at = position[name]
        match call, words:
            case "startup" | "startup-ends" | "image-sizes" | "apply", _:
                pass
            case "sdo-read", [index, sub, "->", *came]:
                start.append(f"0 {at} sdo-read 0x{index}:{sub} -> {answer(came, listed(''.join(came[1:])))}")
            case "sdo-write", [index, sub, data, "->", *came]:
                start.append(f"0 {at} sdo-write 0x{index}:{sub} {listed(data)} -> {answer(came, '()')}")
            case "register-write", [address, data, "->", *came]:
                start.append(f"0 {at} register-write 0x{address} {listed(data)} -> {answer(came, '()')}")
            case ("decode", [_, image]) | ("encode", [image]):
                if call == "decode":
                    period[name] = int(words[0])
                if last.get((name, call)) != image:
                    last[name, call] = image
                    what = "inputs" if call == "decode" else "outputs"
                    images.append((period[name], call == "encode", at, f"{what} {listed(image)}"))
            case _:
                raise ValueError(f"no known line: {line}")
        if call.startswith(("sdo", "register")) and name in period:
            raise ValueError(f"not at the start: {line}")
    images.sort()
    return start + [f"{period} {at} {what}" for period, _, at, what in images]


def in_the_present_format(text: str) -> str:
    """`unit` goes into the scale, a fallback block lists what it sets, holds and stops, and the light
    lift is a combined axis."""
    lift = r"\[abstraction\.LightLift\]\nsecond_light_higher_by = (\d+)\n"
    text = re.sub(lift, r'[combined_axis.LightLift]\ngroup = "Light lift"\naxes = { Light1 = 0, Light2 = \1 }\n', text)
    lines, unit = [], None
    for line in text.splitlines():
        if line.startswith("unit = "):
            unit = line
            continue
        lines.append(line)
        if re.fullmatch(r"\[signal\.\w+\.scale\]", line):
            lines.append(unit)
            unit = None
    text = "\n".join(lines) + "\n"
    for name, block in tomllib.loads(text)["function"].items():
        if block["type"] != "fallback":
            continue
        outputs, axes = block["outputs"], block["axes"]
        held = [output for output, to in outputs.items() if to == "hold"]
        assert all(what == "stop" for what in axes.values()), axes
        for old in ("outputs", "axes"):
            text = re.sub(rf"\[function\.{name}\.{old}\]\n(?:[^\[\n].*\n)*\n?", "", text)
        written = {bool: lambda value: str(value).lower(), int: str, float: str}
        states = [f"{output} = {written[type(to)](to)}" for output, to in outputs.items() if to != "hold"]
        lists = "".join(f"{key} = {names}\n".replace("'", '"') for key, names in (("hold", held), ("stop", list(axes))))
        table = rf'(\[function\.{name}\]\n(?:[^\[\n].*\n)*)'
        text = re.sub(table, lambda found: found[1] + lists + f"\n[function.{name}.set]\n" + "\n".join(states) + "\n", text)
    return text


for recording in map(Path, sys.argv[1:]):
    name = recording.name.removeprefix("drives-").removesuffix(".txt.gz")
    machine = recording.with_name(f"drives-{name}.toml").read_text()
    with gzip.open(recording, "rt") as recorded:
        lines = ring_lines(recorded, positions(tomllib.loads(machine)))
    with gzip.open(recording.with_name(f"ring-{name}.txt.gz"), "xt") as ring:
        ring.writelines(line + "\n" for line in lines)
    with recording.with_name(f"ring-{name}.toml").open("x") as present:
        present.write(in_the_present_format(machine))
    print(f"ring-{name}: {len(lines)} lines")
