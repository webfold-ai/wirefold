"""Paired CLI benchmark. Run with dfdiff wirefold-inventory upstream xdelta3."""
import csv
import hashlib
import itertools
import json
import random
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from statistics import median

df, wf, cdc, xd = map(lambda p: str(Path(p).resolve()), sys.argv[1:])
sha = lambda b: hashlib.sha256(b).hexdigest()


def run(*args):
    start = time.monotonic_ns()
    data = subprocess.check_output(args, timeout=60)
    return (time.monotonic_ns() - start) // 1000, data


def experiment(root, size, entropy, edit, seed):
    rng = random.Random(seed)
    raw = rng.randbytes(size if entropy == "random" else 4096)
    base = raw * (size // len(raw))
    mid = size // 2
    target = {"same": lambda: base,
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
        return run(df, "--binary-" + name, "--wirefold-bin", wf, *args)

    def plan():
        times["plan"], data = binary("plan", b)
        chunks = json.loads(data)
        assert bytes(chunks["root"]).hex() == tp and chunks["size"] == len(target)
        times["chunks"] = [(c["offset"], c["length"]) for c in chunks["chunks"]]

    def upstream():
        times["cdc"], data = run(cdc, b)
        times["oracle"] = [tuple(map(int, line.split())) for line in data.splitlines()]

    def wire():
        times["pack"], data = binary("pack", a, b, pack)
        manifest = (pack / "manifest").read_bytes()
        pin = sha(manifest)
        assert data.strip().decode() == pin
        times["apply"], _ = binary("apply", a, pack, pin, bp, tp, root / "restored")
        assert (root / "restored").read_bytes() == target
        times["manifest"] = len(manifest)
        times["wire"] = sum(p.stat().st_size for p in pack.iterdir())

    def xdelta():
        times["encode"], _ = run(xd, "-e", "-s", a, b, delta)
        times["decode"], _ = run(xd, "-d", "-s", a, delta, root / "decoded")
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
                                   ["same", "insert", "sparse", "replace"], range(5)))
    random.Random(47).shuffle(cases)
    rows = []
    for case in cases:
        with tempfile.TemporaryDirectory() as tmp:
            rows.append(experiment(Path(tmp), *case))
    writer = csv.DictWriter(sys.stdout, fieldnames=list(rows[0]), lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    # Paired seed blocks preserve the entire size x entropy x edit matrix.
    # Compare log ratios jointly with a max-statistic sign-flip test.
    import math
    def contrasts(row):
        return [math.log(row[a] / row[b]) for a, b in
                [("wire", "xdelta"), ("pack", "encode"), ("apply", "decode"), ("plan", "cdc")]]
    blocks = [[sum(v) / len(v) for v in zip(*(contrasts(r) for r in rows if r["seed"] == seed))]
              for seed in range(5)]
    def statistic(signs):
        return max(abs(sum(s * y for s, y in zip(signs, axis))) for axis in zip(*blocks))
    observed = statistic([1]*5)
    null = [statistic(s) for s in itertools.product([-1, 1], repeat=5)]
    print("joint p", sum(t >= observed for t in null)/len(null), file=sys.stderr)
    for edit in ["all", "same", "insert", "sparse", "replace"]:
        group = [r for r in rows if edit in ("all", r["edit"])]
        print(edit, {key: median(r[key] for r in group) for key in
                     ("cdc","plan","pack","apply","encode","decode","wire","xdelta")}, file=sys.stderr)


if __name__ == "__main__":
    main()
