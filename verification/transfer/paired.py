"""Paired CLI benchmark. Run with dfdiff wirefold-inventory upstream xdelta3."""
from transfer_guard import require_limits
require_limits()

import csv
import hashlib
import itertools
import json
import random
import resource
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from statistics import median

direct = sys.argv[1] == "-"
df, wf, cdc, xd = map(lambda p: str(Path(p).resolve()), sys.argv[1:])
SEEDS = 16
EDITS = ["same","insert","sparse","replace","irregular","move"]
os.environ.pop("WIREFOLD_DELTA_FORMAT", None)
os.environ.pop("XDELTA", None)
sha = lambda b: hashlib.sha256(b).hexdigest()


def run(*args):
    r0 = resource.getrusage(resource.RUSAGE_CHILDREN)
    start = time.monotonic_ns()
    data = subprocess.check_output(args, timeout=60)
    elapsed = (time.monotonic_ns() - start) // 1000
    r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu = round((r1.ru_utime+r1.ru_stime-r0.ru_utime-r0.ru_stime)*1e6)
    return elapsed, cpu, data


def experiment(root, size, entropy, edit, seed):
    rng = random.Random(seed)
    raw = rng.randbytes(size if entropy == "random" else 4096)
    base = raw * (size // len(raw))
    mid = size // 2
    def irregular():
        b = bytearray(base)
        for i in range(0, size, 16384):
            j = i + rng.randrange(16352)
            b[j:j+32] = rng.randbytes(32)
        return bytes(b)

    def move():
        # Unaligned block rotation with two independent unaligned edits.
        return (base[mid+17:] + rng.randbytes(21) + base[23:mid+17]
                + rng.randbytes(13) + base[:23])

    target = {"move": move, "irregular": irregular, "same": lambda: base,
              "insert": lambda: base[:mid] + b"insert" + base[mid:],
              "sparse": lambda: b"".join(bytes([base[i] ^ 1]) + base[i+1:i+32768]
                                         for i in range(0, size, 32768)),
              "replace": lambda: rng.randbytes(size)}[edit]()
    a, b, pack, delta = (root / name for name in ("base", "target", "pack", "delta"))
    a.write_bytes(base)
    b.write_bytes(target)
    bp, tp = sha(base), sha(target)
    times = {}

    def binary(name, *args):
        if direct:
            op = {"plan":"chunk-plan", "pack":"delta-pack", "apply":"delta-apply"}[name]
            return run(wf, op, *args)
        return run(df, "--binary-" + name, "--wirefold-bin", wf, *args)

    def plan():
        times["plan"], times["plan_cpu"], data = binary("plan", b)
        chunks = json.loads(data)
        assert bytes(chunks["root"]).hex() == tp and chunks["size"] == len(target)
        times["chunks"] = [(c["offset"], c["length"]) for c in chunks["chunks"]]

    def upstream():
        times["cdc"], times["cdc_cpu"], data = run(cdc, b)
        times["oracle"] = [tuple(map(int, line.split())) for line in data.splitlines()]

    def wire():
        times["pack"], times["pack_cpu"], data = binary("pack", a, b, pack)
        manifest = (pack / "manifest").read_bytes()
        assert manifest[:4] == b"WFD2"
        times["mode"] = ["raw","program","periodic","same"][manifest[4]]
        assert len(manifest) <= len(target) + 5
        pin = sha(manifest)
        assert data.strip().decode() == pin
        times["apply"], times["apply_cpu"], _ = binary("apply", a, pack, pin, bp, tp, root / "restored")
        assert (root / "restored").read_bytes() == target
        times["manifest"] = len(manifest)
        times["wire"] = sum(p.stat().st_size for p in pack.iterdir())

    def xdelta():
        times["encode"], times["encode_cpu"], _ = run(xd, "-e", "-s", a, b, delta)
        times["decode"], times["decode_cpu"], _ = run(xd, "-d", "-s", a, delta, root / "decoded")
        assert (root / "decoded").read_bytes() == target
        times["xdelta"] = delta.stat().st_size

    order = [upstream, plan, wire, xdelta]
    rng.shuffle(order)
    for op in order:
        op()
    assert times.pop("oracle") == times["chunks"]
    return dict(size=size, entropy=entropy, edit=edit, seed=seed,
                order="".join(op.__name__[0] for op in order),
                chunks=len(times.pop("chunks")), **times)


def main():
    cases = list(itertools.product([262144, 2097152], ["random", "repeat"],
                                   EDITS, range(SEEDS)))
    random.Random(47).shuffle(cases)
    rows = []
    for i,case in enumerate(cases):
        if i%32==0: print(i, file=sys.stderr, flush=True)
        with tempfile.TemporaryDirectory() as tmp:
            rows.append(experiment(Path(tmp), *case))
        if i == 0:
            writer = csv.DictWriter(sys.stdout, fieldnames=sorted(rows[0]), lineterminator="\n")
            writer.writeheader()
        writer.writerow(rows[-1])
        sys.stdout.flush()
    summary(rows)


def summary(rows):
    assert len(rows) == len({(r['size'], r['seed'], r['entropy'], r['edit']) for r in rows}) == SEEDS*4*len(EDITS)
    # Paired seed blocks preserve the entire size x entropy x edit matrix.
    # Compare log ratios jointly with a max-statistic sign-flip test.
    import math
    def contrasts(row):
        return [math.log(row[a] / row[b]) for a, b in
                [("wire", "xdelta"), ("pack", "encode"), ("apply", "decode"), ("plan", "cdc")]]
    blocks = [[sum(v) / len(v) for v in zip(*(contrasts(r) for r in rows if r["seed"] == seed))]
              for seed in range(SEEDS)]
    def statistic(signs):
        return max(abs(sum(s * y for s, y in zip(signs, axis))) for axis in zip(*blocks))
    observed = statistic([1]*SEEDS)
    null = [statistic(s) for s in itertools.product([-1, 1], repeat=SEEDS)]
    print("joint p", sum(t >= observed for t in null)/len(null), file=sys.stderr)
    for edit in ["all"] + EDITS:
        group = [r for r in rows if edit in ("all", r["edit"])]
        print(edit, {key: median(r[key] for r in group) for key in
                     ("cdc","plan","pack","apply","encode","decode","wire","xdelta")}, file=sys.stderr)


        smaller = [r["wire"] < r["xdelta"] for r in group]
        wf_time = [r["pack"] + r["apply"] for r in group]
        xd_time = [r["encode"] + r["decode"] for r in group]
        ratios = [x / w for w, x in zip(wf_time, xd_time)]
        print("bytes", *(sum(r[k] for r in group) for k in ("wire", "xdelta")),
              "roundtrip medians", median(wf_time), median(xd_time),
              "median paired speedup", median(ratios),
              "smaller, faster, both", sum(smaller), sum(t > 1 for t in ratios),
              sum(b and t > 1 for b, t in zip(smaller, ratios)), file=sys.stderr)


if __name__ == "__main__":
    main()
