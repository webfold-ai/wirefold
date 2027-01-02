"""Actual TLS and bearer-scoped immutable GETs; no public network."""
import hashlib,http.server,importlib.util, pathlib,ssl,subprocess,tempfile,threading,sys,time,json
p=pathlib.Path(__file__).with_name("rasl-inventory.py")
spec=importlib.util.spec_from_file_location("rasl",p);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
exe=pathlib.Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d)
    def build(n,ids):
        return subprocess.check_output([str(exe),"build",str(root/n)],input="".join(x+"\n" for x in ids),text=True).strip()
    a=hashlib.sha256(b"a").hexdigest();b=hashlib.sha256(b"b").hexdigest();c=hashlib.sha256(b"c").hexdigest()
    ap=build("a",[a,b]);bp=build("b",[b,c])
    blobs={m.cid(bp):(root/"b/manifest").read_bytes()}
    for f in (root/"b").iterdir():
        if f.name!="manifest":blobs[m.cid(f.name)]=f.read_bytes()
    subprocess.run(["openssl","req","-x509","-newkey","rsa:2048","-nodes","-days","1","-subj","/CN=localhost","-addext","subjectAltName=DNS:localhost","-keyout",str(root/"key"),"-out",str(root/"cert")],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,check=True)
    requests=[]
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.headers.get("Authorization")!="Bearer fixture":
                self.send_error(403);return
            key=self.path.removeprefix("/.well-known/rasl/")
            if key not in blobs:self.send_error(404);return
            data=blobs[key]
            self.send_response(200);self.send_header("Content-Length",str(len(data)));self.end_headers();self.wfile.write(data)
        def log_message(self,*args):pass
    server=http.server.ThreadingHTTPServer(("127.0.0.1",0),Handler)
    ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);ctx.load_cert_chain(root/"cert",root/"key");server.socket=ctx.wrap_socket(server.socket,server_side=True)
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    def run(token="fixture",max_reads=257,pin=bp):
        return m.reconcile(exe,root/"a",ap,pin,"localhost","127.0.0.1",server.server_port,token,max_reads,1048576,str(root/"cert"))
    try:
        result,reads,size=run();assert set(result.splitlines())=={"local-only "+a,"remote-only "+c}
        print(f"authenticated exact diff: {reads} remote GETs, {size} bytes")
        for label,action in [("bad token",lambda:run(token="wrong")),("budget",lambda:run(max_reads=1)),("untrusted root",lambda:run(pin="0"*64))]:
            try:action()
            except ValueError:print("rejected",label)
            else:raise AssertionError(label)
        # Dense churn across 64 buckets: pack and individual retrieval must
        # produce exactly the same result. Sparse changes stay in bucket mode.
        left=[f"{i:02x}"+("00"*30)+"01" for i in range(64)]
        right=[f"{i:02x}"+("00"*30)+"02" for i in range(64)]
        lp=build("dense-left",left);rp=build("dense-right",right)
        rdir=root/"dense-right"; packed=root/"pack"
        pack_pin,pack_bytes=subprocess.check_output([str(exe),"pack",str(rdir),rp,str(packed)],text=True).split()
        assert int(pack_bytes)==2048
        for f in rdir.iterdir():
            pin=rp if f.name=="manifest" else f.name
            blobs[m.cid(pin)]=f.read_bytes()
        blobs[m.cid(pack_pin)]=packed.read_bytes()
        def dense(pack=None,max_reads=257,extra=1048576):
            return m.reconcile(exe,root/"dense-left",lp,rp,"localhost","127.0.0.1",server.server_port,"fixture",max_reads,1048576,str(root/"cert"),pack,extra)
        for trial in range(3):
            for pack,expected_reads in [(None,65),(pack_pin,2)]:
                requests.clear();start=time.monotonic()
                output,gets,nbytes=dense(pack)
                assert set(output.splitlines())=={"local-only "+x for x in left}|{"remote-only "+x for x in right}
                assert gets==expected_reads==len(requests)
                print(json.dumps(dict(trial=trial,mode="pack" if pack else "buckets",gets=gets,bytes=nbytes,ms=(time.monotonic()-start)*1000)),flush=True)
        assert dense(pack_pin,max_reads=2,extra=0)[1]==2
        original_pack=blobs[m.cid(pack_pin)]
        blobs[m.cid(pack_pin)]=bytes(len(original_pack))
        try:dense(pack_pin)
        except ValueError:print("rejected corrupt packed object")
        else:raise AssertionError("corrupt pack accepted")
        blobs[m.cid(pack_pin)]=original_pack
        # Even a correctly hashed different pack cannot satisfy the manifest.
        other=bytes(len(original_pack));other_pin=hashlib.sha256(other).hexdigest()
        blobs[m.cid(other_pin)]=other
        try:dense(other_pin)
        except subprocess.CalledProcessError:print("rejected pack bound to wrong inventory")
        else:raise AssertionError("wrong inventory pack accepted")
        sparse=left.copy();sparse[0]=right[0];sparse[1]=right[1]
        sp=build("sparse-left",sparse)
        # Only two remote buckets differ? Use the matching full left root as
        # remote, with two changes and strict no-extra-bytes budget instead.
        spack=root/"left-pack"
        lpin,_=subprocess.check_output([str(exe),"pack",str(root/"dense-left"),lp,str(spack)],text=True).split()
        for f in (root/"dense-left").iterdir():
            blobs[m.cid(lp if f.name=="manifest" else f.name)]=f.read_bytes()
        blobs[m.cid(lpin)]=spack.read_bytes()
        out,gets,_=m.reconcile(exe,root/"sparse-left",sp,lp,"localhost","127.0.0.1",server.server_port,"fixture",257,1048576,str(root/"cert"),lpin,0)
        assert gets==3 and len(out.splitlines())==4
        print("sparse strict-byte plan retained individual GETs")
        original=blobs[m.cid(bp)];blobs[m.cid(bp)]=bytes(len(original))
        try:run()
        except ValueError:print("rejected corrupted manifest")
        else:raise AssertionError("corruption accepted")
    finally:server.shutdown();server.server_close();thread.join()

