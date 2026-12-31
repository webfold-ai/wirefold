import hashlib, sys, pathlib, statistics, subprocess, tempfile, time, json
exe=sys.argv[1]
def build(p,ids):
    t=time.perf_counter()
    pin=subprocess.check_output([exe,'build',str(p)],input=''.join(x+'\n' for x in ids),text=True).strip()
    return pin, (time.perf_counter()-t)*1000
for n in [10000,100000]:
    a=[hashlib.sha256(str(i).encode()).hexdigest() for i in range(n)]
    with tempfile.TemporaryDirectory() as d:
        p=pathlib.Path(d); ap,prep=build(p/'a',a)
        for k in [0,1,10,100,1000]:
            b=a[k:]+[hashlib.sha256(str(i).encode()).hexdigest() for i in range(n,n+k)]
            bp,other=build(p/str(k),b)
            args=[exe,'diff',str(p/'a'),ap,str(p/str(k)),bp]
            t=[]
            for _ in range(9):
                start=time.perf_counter();r=subprocess.run(args,capture_output=True,text=True,check=True);t.append((time.perf_counter()-start)*1000)
                lines=set(r.stdout.splitlines())
                assert lines=={'local-only '+x for x in a[:k]}|{'remote-only '+x for x in b[n-k:]} if k else not lines
            stats=dict(v.split('=') for v in r.stderr.split())
            print(json.dumps(dict(n=n,k=k,build_left_ms=round(prep,3),build_right_ms=round(other,3),median_ms=round(statistics.median(t),3),max_ms=round(sorted(t)[-1],3),physical_read_calls=2+int(stats['bucket_reads']),physical_bytes=36880+int(stats['bucket_bytes']),full_inventory_bytes=n*64)),flush=True)
