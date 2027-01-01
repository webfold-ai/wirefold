"""Linux syscall failure checks for the production apply path. Run under ci-memory.sh."""
import hashlib
import subprocess
import sys
import tempfile
from pathlib import Path

if not __debug__:
    raise RuntimeError("checks require assertions")
wf = Path(sys.argv[1]).resolve()
def sha(data):
    return hashlib.sha256(data).hexdigest()

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    base, target = b"original", b"new verified bytes"
    packet = b"WFD2\x00" + target
    (root / "manifest").write_bytes(packet)
    (root / "base").write_bytes(base)
    args = [wf, "delta-apply", "base", ".", sha(packet), sha(base), sha(target), "out"]
    # The first fsync persists the staging file. The second syncs its directory.
    for call, occurrence, linked in [
        ("write", 1, False), ("fsync", 1, False), ("link", 1, False),
        ("unlink", 1, True), ("fsync", 2, True),
    ]:
        out = root / "out"
        trace = root / "trace"
        def run(syscall):
            return subprocess.run(["strace", "-qq", "-o", trace,
                "-e", "trace=write,fsync,link,linkat,unlink,unlinkat",
                "-e", f"inject={syscall}:error=EIO:when={occurrence}", *args],
                cwd=root, capture_output=True, timeout=30)
        result = run(call)
        if "INJECTED" not in trace.read_text() and call in ("link","unlink"):
            assert result.returncode == 0 and out.read_bytes() == target
            out.unlink()
            result = run(call+"at")
        assert "INJECTED" in trace.read_text(), trace.read_text()
        assert result.returncode == 1, result.stderr
        assert out.exists() == linked
        if linked:
            assert out.read_bytes() == target and b"published" in result.stderr
            out.unlink()
        stages = list(root.glob(".wirefold-delta-*"))
        assert len(stages) == int(call == "unlink"), stages
        for path in stages:
            assert path.read_bytes() == target
            path.unlink()
        print("fault verified", call, occurrence, "visible", linked)

    # The pipelined path must discard even a fully written candidate if
    # the target digest fails, with no surviving staging or destination name.
    large = bytes(range(256)) * 4096
    (root / "base").write_bytes(large)
    packet = b"WFD2\x00" + large[::-1]
    (root / "manifest").write_bytes(packet)
    bad = [wf, "delta-apply", "base", ".", sha(packet), sha(large), sha(large), "wrong"]
    result = subprocess.run(bad, cwd=root, capture_output=True, timeout=30)
    assert result.returncode == 1 and b"target identity" in result.stderr, result.stderr
    assert not (root / "wrong").exists() and not list(root.glob(".wirefold-delta-*"))
    print("failed pipelined target check left no links")
