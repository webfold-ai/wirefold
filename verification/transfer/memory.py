"""Linux wait4 RSS (KiB). Small parent, sparse zero files, full-size output."""
import hashlib
import os
from pathlib import Path
import sys
import tempfile

df, wf = [str(Path(p).resolve()) for p in sys.argv[1:]]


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


print("mib,pack_kib,apply_kib", flush=True)
for size in [1, 16, 64]:
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        with open("base", "wb") as f:
            f.truncate(size * 1024**2)
        pin = digest("base")
        pack = measure("pack", "base", "base", "dir")
        mp = digest("dir/manifest")
        assert Path("stdout").read_text().strip() == mp
        apply = measure("apply", "base", "dir", mp, pin, pin, "restored")
        assert digest("restored") == pin
        print(size, pack, apply, sep=",", flush=True)
