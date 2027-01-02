"""Linux syscall failure checks for the production apply path. Run under ci-memory.sh."""
from transfer_guard import require_limits
require_limits()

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

    # Kill the actual process at each fsync boundary. This tests process
    # death on the live filesystem. It does not simulate a device reset.
    for occurrence in (1, 2):
        trace = root / "killed"
        result = subprocess.run(["strace", "-qq", "-o", trace, "-e", "trace=fsync",
                                 "-e", f"inject=fsync:signal=SIGKILL:when={occurrence}",
                                 *args], cwd=root, capture_output=True, timeout=30)
        assert result.returncode != 0 and "killed by SIGKILL" in trace.read_text(), result.stderr
        assert out.exists() == (occurrence == 2)
        if out.exists():
            assert out.read_bytes() == target
            out.unlink()
        for stage in root.glob(".wirefold-delta-*"):
            assert stage.stat().st_mode & 0o777 == 0o600
            stage.unlink()
        print("process death at fsync", occurrence, "visible", occurrence == 2)

    result = subprocess.run(["strace", "-qq", "-o", trace, "-e", "trace=write",
                             "-e", "inject=write:error=EINTR:when=1", *args],
                            cwd=root, capture_output=True, timeout=30)
    assert "INJECTED" in trace.read_text() and result.returncode == 0
    assert out.read_bytes() == target
    out.unlink()
    print("interrupted write retried")

    # exec preserves the child's pid. Occupy its staging names before
    # starting the actual CLI, including a symlink to a protected file.
    victim = root / "victim"
    victim.write_bytes(b"must survive")
    for count, alias in [(99, False), (100, False), (0, True)]:
        child = """
import os, sys
from pathlib import Path
count, alias, *args = sys.argv[1:]
name = lambda i: Path(f'.wirefold-delta-{os.getpid()}-{i}')
for i in range(int(count)):
    name(i).symlink_to('victim')
if int(alias):
    args[-1] = str(name(0))
os.execv(args[0], args)
"""
        proc = subprocess.Popen([sys.executable, "-c", child, str(count), str(int(alias)), *args],
                                cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        _, err = proc.communicate(timeout=30)
        output = root / (f".wirefold-delta-{proc.pid}-0" if alias else "out")
        assert victim.read_bytes() == b"must survive"
        if count == 100:
            assert proc.returncode == 1 and b"temporary file collision" in err, err
            assert not output.exists()
        else:
            assert proc.returncode == 0 and output.read_bytes() == target, err
            assert output.stat().st_mode & 0o777 == 0o600
            output.unlink()
        stages = list(root.glob(".wirefold-delta-*"))
        assert len(stages) == count and all(p.is_symlink() for p in stages)
        for path in stages:
            path.unlink()
        print("stage collisions verified", count, "destination aliases candidate", alias)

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
