"""Run with CACHE dfdiff wirefold-inventory upstream xdelta3 [REPEATS]."""
from transfer_guard import require_limits
require_limits()

import base64, csv, hashlib, io, json, os, random, subprocess, sys, tarfile, tempfile, time
from pathlib import Path

# Use published release pairs. Never execute package contents.
sources = [
    ("typescript", "lib/typescript.js", ["5.7.2","5.7.3","5.8.2","5.8.3"]),
    ("react-dom", "cjs/react-dom.production.min.js", ["17.0.1","17.0.2","18.0.0","18.1.0"]),
    ("@esbuild/linux-x64", "bin/esbuild", ["0.24.0","0.24.1","0.24.2","0.25.0"]),
    ("esbuild-wasm", "esbuild.wasm", ["0.24.0","0.24.1","0.24.2","0.25.0"]),
    ("lodash", "lodash.js", ["4.17.18","4.17.19","4.17.20","4.17.21"]),
]
original = {p for p, _, _ in sources}
sources += [
    ("three", "build/three.module.js", ["0.150.0","0.151.0","0.152.0","0.153.0"]),
    ("prettier", "standalone.js", ["3.1.0","3.2.0","3.3.0","3.4.0"]),
    ("@rollup/rollup-linux-x64-gnu", "rollup.linux-x64-gnu.node", ["4.28.0","4.30.0","4.32.0","4.34.0"]),
    ("@esbuild/linux-arm64", "bin/esbuild", ["0.24.0","0.24.1","0.24.2","0.25.0"]),
    ("@esbuild/darwin-arm64", "bin/esbuild", ["0.24.0","0.24.1","0.24.2","0.25.0"]),
]
def fetch(item):
    pkg, path, v = item
    name = pkg.split("/")[-1]
    dest = cache / (name + "-" + v)
    if not dest.exists() or (pkg not in original and dest not in validated):
        url = f"https://registry.npmjs.org/{pkg}/-/{name}-{v}.tgz"
        data = subprocess.check_output(["curl","-fsSL","--retry","3",url],timeout=180)
        if pkg not in original:
            meta = json.loads(subprocess.check_output(
                ["curl","-fsSL","--retry","3",f"https://registry.npmjs.org/{pkg.replace('/', '%2F')}/{v}"],timeout=90))
            assert meta["name"] == pkg and meta["version"] == v
            assert meta["dist"]["integrity"] == "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode()
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as ar:
            member = ar.getmember("package/"+path)
            assert member.isfile() and 0 < member.size <= 64*1024**2
            dest.write_bytes(ar.extractfile(member).read())
        validated.add(dest)
    return dest

validated = set()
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
    if not __debug__ or rounds < 7: raise RuntimeError('assertions and trials required')
    os.environ.pop("XDELTA",None)
    os.environ.pop("WIREFOLD_DELTA_FORMAT",None)
    sha=lambda b:hashlib.sha256(b).hexdigest()
    def run(*cmd):
        t=time.monotonic_ns()
        out=subprocess.check_output(cmd,timeout=90)
        return (time.monotonic_ns()-t)//1000, out

    # Filesystem work, process startup, checksums and publication are timed.
    # Time independent fresh encodes and decode the same packet for all orders.
    pairs=[(p,f,a,b) for p,f,vs in sources for a,b in zip(vs,vs[1:])]
    random.Random(45).shuffle(pairs)
    known={}
    for line in Path(__file__).resolve().with_name("revision-pins.txt").read_text().splitlines():
        pkg,a,b,bp,tp,_=line.split()
        known[pkg,a,b]=(bp,tp)
    for line in Path(__file__).resolve().with_name("extended-pins.txt").read_text().splitlines():
        pkg,a,b,bp,tp=line.split()
        assert (pkg,a,b) not in known
        known[pkg,a,b]=(bp,tp)
    assert set(known)=={(p,a,b) for p,_,a,b in pairs}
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
            encoders = {
                "df": [df,"--binary-pack","--wirefold-format=v3","--wirefold-bin",wf,"a","b","p"],
                "wf": [wf,"delta-pack","a","b","p"],
                "xd": [xd,"-e","-s","a","b","d"],
            }
            samples = []
            data = delta = None
            os.environ["WIREFOLD_DELTA_FORMAT"] = "v3"
            for trial in range(7):
                order = list(encoders)
                random.Random(1000000 + k*10000 + trial).shuffle(order)
                times = {"encode_order": "-".join(order)}
                for route in order:
                    elapsed, stdout = run(*encoders[route])
                    times[route] = elapsed
                    if route == "xd":
                        candidate = Path("d").read_bytes()
                        assert delta is None or delta == candidate
                        delta = candidate
                        if trial < 6:
                            Path("d").unlink()
                    else:
                        candidate = Path("p/manifest").read_bytes()
                        assert list(Path("p").iterdir()) == [Path("p/manifest")]
                        assert data is None or data == candidate
                        assert stdout == sha(candidate).encode()+b"\n" and len(candidate) <= len(b)+5
                        data,mp = candidate,stdout
                        if trial < 6 or route != [x for x in order if x!="xd"][-1]:
                            Path("p/manifest").unlink()
                            Path("p").rmdir()
                samples.append(times)
            del os.environ["WIREFOLD_DELTA_FORMAT"]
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
                         pack_us=samples[r]["df"] if r<7 else "",
                         direct_pack_us=samples[r]["wf"] if r<7 else "",
                         encode_us=samples[r]["xd"] if r<7 else "",
                         encode_order=samples[r]["encode_order"] if r<7 else "",
                         **{key+"_us":us[key] for key in ops})
                if r==0: print(pkg,old,new,bp,tp,sha(data),file=sys.stderr,flush=True)
                if writer is None:
                    writer=csv.DictWriter(sys.stdout,fieldnames=sorted(row),lineterminator="\n")
                    writer.writeheader()
                writer.writerow(row)
                sys.stdout.flush()
            os.chdir(cache)
