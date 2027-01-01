"""Linux integration controls. Pass dfdiff and wirefold-inventory paths."""
from transfer_guard import require_limits
require_limits()

import copy
import hashlib
import json
import os
import random
import resource
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

df, wf = (str(Path(p).resolve()) for p in sys.argv[1:])
sha = lambda b: hashlib.sha256(b).hexdigest()
limit = 64 * 1024**2


def cli(mode, *args):
    return [df, "--binary-" + mode, "--wirefold-bin", wf, *args]


def invoke(mode, *args, fail=False, **kwargs):
    result = subprocess.run(cli(mode, *args), capture_output=True, timeout=45, **kwargs)
    if fail:
        assert result.returncode == 1 and b"panicked" not in result.stderr, result
        assert not result.stdout
    else:
        assert result.returncode == 0, result.stderr
    return result.stdout.strip().decode()


def short_write():
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    resource.setrlimit(resource.RLIMIT_FSIZE, (32, 32))


def test(legacy):
    a, b, pack, out = map(Path, ["old ;", "new $x", "pack", "out"])
    base = random.Random(45).randbytes(1024**2)
    target = base[:117000] + b"insert" + base[117000:]
    a.write_bytes(base)
    b.write_bytes(target)
    bp, tp = sha(base), sha(target)
    pin = invoke("pack", a, b, pack)
    manifest = pack / "manifest"
    saved = manifest.read_bytes()
    assert sha(saved) == pin
    if legacy:
        plan = json.loads(saved)
        literal = next(p for p in pack.iterdir() if p != manifest)
        raw = literal.read_bytes()
    else:
        assert saved.startswith(b"WFD2") and len(saved) < 48
        assert list(pack.iterdir()) == [manifest]

    def reject(mp=pin, base_pin=bp, target_pin=tp, **kwargs):
        invoke("apply", a, pack, mp, base_pin, target_pin, out, fail=True, **kwargs)
        assert not out.exists() and not list(Path().glob(".wirefold-delta-*"))

    reject("f"*64)
    reject(base_pin="e"*64)
    reject(target_pin="a"*64)
    reject(target_pin="X"*64)
    a.write_bytes(base[::-1])
    reject()
    a.write_bytes(base)
    if legacy:
        for content in [raw[:-1], raw+b"x", bytes([raw[0]^1])+raw[1:]]:
            literal.write_bytes(content)
            reject()
        literal.unlink()
        reject()
        literal.write_bytes(raw)
    for broken in [saved+b" ", saved[:-1], b"{" + b" " * (2*1024**2)]:
        manifest.write_bytes(broken)
        reject()
        if broken != saved+b" ":
            reject(sha(broken))
    if not legacy:
        for invalid in [b"WFD2" + bytes([255]), saved + b"x", saved[:-2],
                        b"WFD2\0" + target[::-1], b"WFD2\1\1\3\xff\x7f",
                        b"WFD2\2\0\0\1"]:
            manifest.write_bytes(invalid)
            reject(sha(invalid))
        reject(target_pin="0"*64)
    else:
        for fault in ["version","length","offset","digest","order","extra","size","target"]:
            bad = copy.deepcopy(plan)
            chunk = next(o["Copy"] for o in bad["ops"] if "Copy" in o)
            if fault == "version": bad["version"] = 2
            if fault == "length": chunk["length"] = 0
            if fault == "offset": chunk["offset"] = 2**64 - 1
            if fault == "digest": chunk["digest"][0] ^= 1
            if fault == "order": bad["ops"].reverse()
            if fault == "extra": bad["extra"] = 1
            if fault == "size": bad["size"] = limit + 1
            if fault == "target": bad["target"] = [0]*32
            data = json.dumps(bad).encode()
            manifest.write_bytes(data)
            reject(sha(data), target_pin="0"*64 if fault == "target" else tp)
    manifest.write_bytes(saved)
    reject(preexec_fn=short_write, restore_signals=False)
    # Force failure before linking even the five-byte identity packet.
    def fail_marker():
        signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        resource.setrlimit(resource.RLIMIT_FSIZE, (2, 2))
    invoke("pack", a, a, "short", fail=True, preexec_fn=fail_marker, restore_signals=False)
    assert not (Path("short")/"manifest").exists() and not list(Path("short").iterdir())
    invoke("pack", a, b, pack, fail=True)
    assert manifest.read_bytes() == saved
    # Test post-link failure independently of pre-link failures.
    with open("/dev/full", "wb") as sink:
        r = subprocess.run(cli("pack", a, b, "committed"), stdout=sink,
                           stderr=subprocess.PIPE, timeout=30)
        assert r.returncode == 1 and b"published" in r.stderr
        assert (Path("committed")/"manifest").read_bytes() == saved
    args = (a, pack, pin, bp, tp, out)
    out.symlink_to(a)
    invoke("apply", *args, fail=True)
    assert out.is_symlink() and a.read_bytes() == base
    out.unlink()
    out.write_bytes(b"keep")
    invoke("apply", *args, fail=True)
    assert out.read_bytes() == b"keep"
    out.unlink()
    racers = [subprocess.Popen(cli("apply", *args), stderr=subprocess.PIPE) for _ in range(6)]
    for child in racers:
        child.communicate(timeout=45)
    assert sorted(p.returncode for p in racers) == [0]+[1]*5
    assert out.read_bytes() == target and not list(Path().glob(".wirefold-delta-*"))
    with open("too-big", "wb") as f:
        f.truncate(limit+1)
    invoke("plan", "too-big", fail=True)
    invoke("pack", a, "too-big", "no-pack", fail=True)
    assert not Path("no-pack").exists()
    for i, (old, new) in enumerate([(b"",b""),(b"x",b""),(b"",b"x"),(base,base)]):
        a.write_bytes(old)
        b.write_bytes(new)
        d = f"case-{i}"
        mp = invoke("pack", a, b, d)
        invoke("apply", a, d, mp, sha(old), sha(new), d+".out")
        assert Path(d+".out").read_bytes() == new


if __name__ == "__main__":
    for version in ("v1", "v2"):
        os.environ["WIREFOLD_DELTA_FORMAT"] = version
        with tempfile.TemporaryDirectory() as tmp:
            os.chdir(tmp)
            test(version == "v1")
            print(version, "transfer contract passed")
    # Explicit selection must win over a conflicting process environment.
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        Path("old").write_bytes(b"abc")
        Path("new").write_bytes(b"abcd")
        for version, inherited in [("v1","v2"), ("v2","v1")]:
            os.environ["WIREFOLD_DELTA_FORMAT"] = inherited
            args = cli("pack", "old", "new", version)
            args.insert(2, "--wirefold-format=" + version)
            pin = subprocess.check_output(args, timeout=45).strip().decode()
            payload = Path(version, "manifest").read_bytes()
            assert sha(payload) == pin and payload.startswith(b"WFD2") == (version == "v2")
            invoke("apply", "old", version, pin, sha(b"abc"), sha(b"abcd"), version + ".out")
            assert Path(version + ".out").read_bytes() == b"abcd"
        print("format override passed")
