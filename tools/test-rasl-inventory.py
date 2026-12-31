"""Actual TLS and bearer-scoped immutable GETs; no public network."""
import hashlib,http.server,importlib.util, pathlib,ssl,subprocess,tempfile,threading,sys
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
        original=blobs[m.cid(bp)];blobs[m.cid(bp)]=bytes(len(original))
        try:run()
        except ValueError:print("rejected corrupted manifest")
        else:raise AssertionError("corruption accepted")
    finally:server.shutdown();server.server_close();thread.join()
