"""Audit and analyse paired.py CSVs. No third-party packages required."""
from transfer_guard import require_limits
require_limits()

import csv
import itertools
import math
from statistics import median
import sys

edits = ("same", "insert", "sparse", "replace", "irregular", "move")
seeds = range(16)
cells = set(itertools.product(seeds, (262144, 2097152), ("random", "repeat"), edits))
previous = {}


def load(path):
    records = {}
    with open(path, newline="") as f:
        for raw in csv.DictReader(f):
            r = {k: v if k in ("entropy","mode","order","edit") else int(v)
                 for k, v in raw.items()}
            key = r["seed"], r["size"], r["entropy"], r["edit"]
            assert key not in records and sorted(r["order"]) == sorted("wpxu")
            assert r["wire"] == r["manifest"]
            fields = ("wire", "xdelta", "mode", "order", "chunks")
            result = tuple(r[k] for k in fields)
            assert previous.setdefault(key, result) == result, key
            r["wf"] = r["pack"] + r["apply"]
            r["xd"] = r["encode"] + r["decode"]
            r["wf_cpu"] = r["pack_cpu"] + r["apply_cpu"]
            r["xd_cpu"] = r["encode_cpu"] + r["decode_cpu"]
            records[key] = r
    assert records.keys() == cells
    return list(records.values())


def report(rows):
    for edit in ("all", *edits, "excluding-replace"):
        group = [r for r in rows if edit in ("all", r["edit"])
                 or (edit == "excluding-replace" and r["edit"] != "replace")]
        speed = [r["xd"] / r["wf"] for r in group]
        print(edit, "n", len(group), "median speedup", round(median(speed), 4),
              "wins", sum(t > 1 for t in speed), "bytes",
              *(sum(r[k] for r in group) for k in ("wire", "xdelta")))
    print("smaller with extra 0/32/96 bytes",
          *(sum(r["wire"] + extra < r["xdelta"] for r in rows) for extra in (0, 32, 96)))
    # Two-sided exact paired sign flips of whole seed blocks.
    # Use mean log ratios within a seed, preserving all 24 dependent cells.
    tests = []
    for a, b in [("wire","xdelta"), ("pack","encode"), ("apply","decode"),
                 ("plan","cdc"), ("wf","xd"), ("wf_cpu","xd_cpu")]:
        logs = [sum(math.log(r[b] / r[a]) for r in rows if r["seed"] == seed) / 24
                for seed in seeds]
        observed = abs(sum(logs))
        extreme = sum(abs(sum(x*s for x,s in zip(logs, signs))) >= observed
                      for signs in itertools.product((-1, 1), repeat=len(seeds)))
        tests.append((extreme / (2**len(seeds)), a, b))
    adjusted = 0
    for i, (p, a, b) in enumerate(sorted(tests)):
        adjusted = max(adjusted, min(1, p * (len(tests) - i)))
        print(a, b, "medians", median(r[a] for r in rows), median(r[b] for r in rows),
              "paired ratio", median(r[b]/r[a] for r in rows), "p", p, "Holm", adjusted)


if __name__ == "__main__":
    for path in sys.argv[1:]:
        print(path)
        report(load(path))
