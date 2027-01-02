"""Linux wait4 RSS (KiB). Small parent, sparse zero files, full-size output."""
from transfer_guard import require_limits
require_limits()

import hashlib
import os
from pathlib import Path
import sys
import tempfile

df, wf = [str(Path(p).resolve()) for p in sys.argv[1:3]]


def measure(stage, *args):
    cmd = [df, "--binary-"+stage, "--wirefold-bin", wf, *args]
    with open("stdout", "wb") as output:
        pid = os.posix_spawn(df, cmd, os.environ,
                             file_actions=[(os.POSIX_SPAWN_DUP2, output.fileno(), 1)])
        _, status, usage = os.wait4(pid, 0)
        assert os.waitstatus_to_exitcode(status) == 0, (cmd, status)
    return usage.ru_maxrss


def digest(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


version = sys.argv[3] if len(sys.argv) == 4 else "v2"
assert version in ("v2","v3") and len(sys.argv) in (3,4)
os.environ["WIREFOLD_DELTA_FORMAT"] = version
print("mib,case,pack_kib,apply_kib", flush=True)
for size in [1, 16, 64]:
    for case, mode in [("same", 3), ("insert", 1), ("raw", 0)]:
        with tempfile.TemporaryDirectory() as tmp:
            os.chdir(tmp)
            total = size * 1024**2
            with open("base", "wb") as f:
                f.truncate(total - (case == "insert"))
            with open("target", "wb") as f:
                f.truncate(total)
                if case == "insert":
                    f.seek(total // 2)
                    f.write(b"x")
                if case == "raw":
                    # Exercise an unmatched 64 MiB payload without buffering
                    # it in this launcher or triggering a periodic XOR.
                    f.seek(0)
                    for _ in range(size):
                        f.write(bytes(range(256)) * 4096)
            bp, tp = digest("base"), digest("target")
            pack = measure("pack", "base", "target", "dir")
            with open("dir/manifest", "rb") as f:
                header = f.read(5)
                if version == "v3" and case == "raw":
                    assert header == b"WFD3\x02"
                    case = "prefix"
                else:
                    assert header == b"WFD2" + bytes([mode])
            mp = digest("dir/manifest")
            assert Path("stdout").read_text().strip() == mp
            apply = measure("apply", "base", "dir", mp, bp, tp, "restored")
            assert digest("restored") == tp
            print(size, case, pack, apply, sep=",", flush=True)
