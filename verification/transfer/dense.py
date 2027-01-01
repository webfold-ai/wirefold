"""Real CLI tests for v3 prefix data, three external digests and publication."""
from transfer_guard import require_limits
require_limits()

import hashlib
import os
import subprocess
import sys
import tempfile
from pathlib import Path

df, wf = (str(Path(p).resolve()) for p in sys.argv[1:])
def run(cmd,*args,ok=True):
    argv=[df,"--binary-"+cmd]
    if cmd=="pack":
        argv.append("--wirefold-format=v3")
    r=subprocess.run([*argv,"--wirefold-bin",wf,*args],capture_output=True,timeout=90)
    assert r.returncode == (0 if ok else 1) and b"panicked" not in r.stderr,r
    return r.stdout

def sha(data):
    return hashlib.sha256(data).hexdigest()

def main():
    # Exercise both digest providers across block, padding and dispatch edges.
    for n in [0,1,55,56,63,64,65,119,120,127,128,4095,4096,4097,524287,524288,1048576]:
        base=(b"\x37\xa4\x30\xec"+b"x"*n)[:n]  # dictionary magic must be raw bytes
        target=(b"prefix-repetition-"+bytes([n%256]))*(1+n//19)
        Path("a").write_bytes(base)
        Path("b").write_bytes(target)
        d=Path(str(n))
        mp=run("pack","a","b",d)
        path=d/"manifest"
        data=path.read_bytes()
        assert mp==(sha(data)+"\n").encode()
        assert len(data)<=len(target)+5
        out=Path("out")
        def apply(m,b,t,ok=False):
            run("apply","a",d,m,b,t,out,ok=ok)
            assert out.exists()==ok and not list(Path(".").glob(".wirefold-delta-*"))
        pins=[sha(data),sha(base),sha(target)]
        apply(*pins,ok=True)
        assert out.read_bytes()==target
        out.unlink()
        if n<4095:
            continue
        assert data.startswith(b"WFD3\2")
        for i in range(3):
            bad=pins.copy()
            bad[i]="0"*64
            apply(*bad)
        for bad in [data[:5],data[:-1],data+data[5:],data+b"!",b"WFD3\1"+data[5:],b"WFD3\xff"+data[5:]]:
            path.write_bytes(bad)
            apply(sha(bad),*pins[1:])
        path.write_bytes(data)
        # A dangling symlink occupies the destination even if its referent is absent.
        out.symlink_to("never-create")
        apply(*pins)
        assert out.is_symlink() and not Path("never-create").exists()
        out.unlink()
    print("17 independent SHA-256 round trips, 54 invalid inputs and 6 no-clobber links passed")

with tempfile.TemporaryDirectory() as tmp:
    os.chdir(tmp)
    main()
