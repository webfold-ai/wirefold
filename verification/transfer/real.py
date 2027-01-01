"""Run with CACHE dfdiff wirefold-inventory upstream xdelta3 [REPEATS]."""
from transfer_guard import require_limits
require_limits()

import csv, hashlib, io, json, os, random, subprocess, sys, tarfile, tempfile, time
from pathlib import Path

# Use published release pairs. Never execute package contents.
sources = [
    ("typescript", "lib/typescript.js", ["5.7.2","5.7.3","5.8.2","5.8.3"]),
    ("react-dom", "cjs/react-dom.production.min.js", ["17.0.1","17.0.2","18.0.0","18.1.0"]),
    ("@esbuild/linux-x64", "bin/esbuild", ["0.24.0","0.24.1","0.24.2","0.25.0"]),
    ("esbuild-wasm", "esbuild.wasm", ["0.24.0","0.24.1","0.24.2","0.25.0"]),
    ("lodash", "lodash.js", ["4.17.18","4.17.19","4.17.20","4.17.21"]),
]
def fetch(item):
    pkg, path, v = item
    name = pkg.split("/")[-1]
    dest = cache / (name + "-" + v)
    if not dest.exists():
        url = f"https://registry.npmjs.org/{pkg}/-/{name}-{v}.tgz"
        data = subprocess.check_output(["curl","-fsSL","--retry","3",url],timeout=180)
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as ar:
            dest.write_bytes(ar.extractfile("package/"+path).read())
    return dest

if __name__ == "__main__":
    cache = Path(sys.argv[1]).resolve()
    cache.mkdir(exist_ok=True)
    if len(sys.argv)==2:
        import concurrent.futures
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            for file in pool.map(fetch, [(p,f,v) for p,f,vs in sources for v in vs]):
                print(file.name,file.stat().st_size,flush=True)
        sys.exit()

    df,wf,cdc,xd = [str(Path(x).resolve()) for x in sys.argv[2:6]]
    rounds = int(sys.argv[6]) if len(sys.argv)>6 else 9
    if not __debug__ or rounds < 1: raise RuntimeError('assertions and trials required')
    os.environ.pop("XDELTA",None)
    os.environ.pop("WIREFOLD_DELTA_FORMAT",None)
    sha=lambda b:hashlib.sha256(b).hexdigest()
    def run(*cmd):
        t=time.monotonic_ns()
        out=subprocess.check_output(cmd,timeout=90)
        return (time.monotonic_ns()-t)//1000, out

    # Filesystem work, process startup, checksums and publication are timed.
    # Generate each patch once. Decode the same bytes in randomized order.
    pairs=[(p,f,a,b) for p,f,vs in sources for a,b in zip(vs,vs[1:])]
    random.Random(45).shuffle(pairs)
    known={}
    for line in Path(__file__).resolve().with_name("revision-pins.txt").read_text().splitlines():
        pkg,a,b,bp,tp,_=line.split()
        known[pkg,a,b]=(bp,tp)
    writer=None
    for k,(pkg,path,old,new) in enumerate(pairs):
        base=fetch((pkg,path,old))
        target=fetch((pkg,path,new))
        a,b=base.read_bytes(),target.read_bytes()
        bp,tp=sha(a),sha(b)
        assert known[pkg,old,new]==(bp,tp)
        with tempfile.TemporaryDirectory() as tmp:
            os.chdir(tmp)
            # Fixed local names also keep the VCDIFF app header constant.
            Path("a").write_bytes(a)
            Path("b").write_bytes(b)
            _,plan=run(df,"--binary-plan","--wirefold-bin",wf,"b")
            _,oracle=run(cdc,"b")
            plan=json.loads(plan)
            assert bytes(plan["root"]).hex()==tp and plan["size"]==len(b)
            extents=[(x["offset"],x["length"]) for x in plan["chunks"]]
            assert extents==[tuple(map(int,x.split())) for x in oracle.splitlines()]
            w,mp=run(df,"--binary-pack","--wirefold-format=v3","--wirefold-bin",wf,"a","b","p")
            x,_=run(xd,"-e","-s","a","b","d")
            data=Path("p/manifest").read_bytes()
            assert list(Path("p").iterdir())==[Path("p/manifest")]
            assert mp==sha(data).encode()+b"\n" and len(data)<=len(b)+5
            pins=[mp.strip().decode(),bp,tp]
            # Materialise and re-read the actual CLI side channel, including LF.
            receipt="".join(pin+"\n" for pin in pins).encode()
            Path("pins").write_bytes(receipt)
            apply_args=["a","p",*Path("pins").read_text().splitlines(),"out"]
            ops={"df":[df,"--binary-apply","--wirefold-bin",wf,*apply_args],
                 "wf":[wf,"delta-apply",*apply_args],
                 "xd":[xd,"-d","-s","a","d","out"]}
            for r in range(rounds):
                order=list(ops)
                random.Random(k*10000+r).shuffle(order)
                us={}
                for key in order:
                    us[key],_=run(*ops[key])
                    assert Path("out").read_bytes()==b
                    Path("out").unlink()
                row=dict(pkg=pkg,old=old,new=new,rep=r,order="-".join(order),
                         target=len(b),mode=data[:5].hex(),chunks=len(extents),
                         payload=len(data),wire=len(data)+len(receipt),vcdiff=Path("d").stat().st_size,
                         pack_us=w,encode_us=x,**{key+"_us":us[key] for key in ops})
                if r==0: print(pkg,old,new,bp,tp,sha(data),file=sys.stderr,flush=True)
                if writer is None:
                    writer=csv.DictWriter(sys.stdout,fieldnames=sorted(row),lineterminator="\n")
                    writer.writeheader()
                writer.writerow(row)
                sys.stdout.flush()
            os.chdir(cache)
