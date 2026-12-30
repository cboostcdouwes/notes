"""What the drivers of a replay sent beside the recorded ones: python3 replayalign.py <recording> <replay's out file>
Per drive the distinct images in order. A change made some periods earlier or later is a shift, not a difference."""
import collections, difflib, sys

def runs(path):
    """Per drive its runs of one image: (period of the first, line, image)."""
    drives, period = collections.defaultdict(list), {}
    for number, line in enumerate(open(path), 1):
        drive, call, *rest = line.split()
        if call == "decode":
            period[drive] = int(rest[0])
        if call == "encode" and (not drives[drive] or drives[drive][-1][2] != rest[0]):
            drives[drive].append((period.get(drive, 0), number, rest[0]))
    return drives

recorded, replayed = map(runs, sys.argv[1:3])
for drive in recorded:
    a, b = recorded[drive], replayed[drive]
    matcher = difflib.SequenceMatcher(None, [x[2] for x in a], [x[2] for x in b], autojunk=False)
    shifts, others = collections.Counter(), []
    for what, i, j, k, l in matcher.get_opcodes():
        if what == "equal":
            shifts.update(b[k + n][0] - a[i + n][0] for n in range(j - i))
        else:
            others.append((a[i:j], b[k:l]))
    print(f"{drive}: {len(a)} images recorded, {len(b)} replayed; made at (periods later: how often) {dict(sorted(shifts.items()))}")
    for only_recorded, only_replayed in others:
        for who, images in (("recorded", only_recorded), ("replayed", only_replayed)):
            for period, line, image in images:
                print(f"  only {who}: period {period}, line {line}: {image}")
