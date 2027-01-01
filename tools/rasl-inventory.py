#!/usr/bin/env python3
"""Reconcile authorized pinned RASL roots over HTTPS using Wirefold's exact plan.
The authority supplies peer hostname, pinned IP, token and root independently.
No redirects, proxies, DNS lookup, or unauthenticated discovery are followed.
"""
import argparse
import base64
import hashlib
import http.client
import ipaddress
import os
from pathlib import Path
import re
import socket
import ssl
import subprocess
import tempfile

def digest(value):
    if not re.fullmatch(r"[0-9a-f]{64}", value):
        raise ValueError("invalid SHA-256")
    return value

def cid(value):
    return "b"+base64.b32encode(b"\x01\x55\x12\x20"+bytes.fromhex(digest(value))).decode().lower().rstrip("=")

def reconcile(executable, local, local_pin, remote_pin, host, ip, port, token, max_reads, max_bytes, ca=None, pack_pin=None, max_pack_extra_bytes=1048576):
    digest(local_pin);digest(remote_pin)
    if pack_pin is not None:digest(pack_pin)
    if not 0<=max_pack_extra_bytes<=64_000_000:raise ValueError("invalid packed byte budget")
    if not re.fullmatch(r"[a-zA-Z0-9.-]+",host) or not token or any(c in token for c in "\r\n"):
        raise ValueError("explicit peer binding and token required")
    ip=str(ipaddress.ip_address(ip))
    if not 1<=port<=65535 or not 1<=max_reads<=257 or not 18440<=max_bytes<=256*1024*1024:
        raise ValueError("invalid retrieval budget")
    context=ssl.create_default_context(cafile=ca)
    reads=0;total=0
    def fetch(pin, size):
        nonlocal reads,total
        if reads>=max_reads or total+size>max_bytes:raise ValueError("reconciliation budget exceeded")
        # Connect only to the separately approved IP; TLS still verifies host.
        conn=http.client.HTTPSConnection(host,port,timeout=10,context=context)
        conn._create_connection=lambda address,timeout,source_address:socket.create_connection((ip,port),timeout,source_address)
        try:
            conn.request("GET","/.well-known/rasl/"+cid(pin),headers={"Authorization":"Bearer "+token,"Accept-Encoding":"identity"})
            r=conn.getresponse()
            if r.status!=200 or r.getheader("Content-Encoding","identity")!="identity":raise ValueError("RASL retrieval denied")
            data=r.read(size+1)
            if len(data)!=size or hashlib.sha256(data).hexdigest()!=pin:raise ValueError("RASL integrity")
            reads+=1;total+=len(data)
            return data
        finally:conn.close()
    with tempfile.TemporaryDirectory() as d:
        remote=Path(d)
        (remote/"manifest").write_bytes(fetch(remote_pin,18440))
        args=[str(executable),"plan",str(local),local_pin,str(remote),remote_pin]
        plan=subprocess.check_output(args,text=True)
        objects=[(digest(pin),int(size)) for pin,size in (line.split() for line in plan.splitlines())]
        if any(not 0<size<=32*1048576 for _,size in objects):raise ValueError("bucket extent")
        selected_bytes=sum(size for _,size in objects)
        # Choose one authenticated packed GET over many individual GETs
        # only if the caller's explicit incremental-byte budget permits it.
        # The independently pinned manifest defines the exact packed extent.
        use_pack=False
        if pack_pin is not None and len(objects)>1:
            packed_size=int(subprocess.check_output([str(executable),"pack-size",str(remote),remote_pin],text=True))
            use_pack=(reads+1<=max_reads and total+packed_size<=max_bytes
                      and selected_bytes<=packed_size<=selected_bytes+max_pack_extra_bytes)
        if use_pack:
            packed=remote/"packed.tmp"
            packed.write_bytes(fetch(pack_pin,packed_size))
            subprocess.run([str(executable),"unpack",*args[2:],str(packed),pack_pin],check=True)
            packed.unlink()
        else:
            if reads+len(objects)>max_reads or total+selected_bytes>max_bytes:
                raise ValueError("reconciliation plan exceeds budget")
            for pin,size in objects:
                (remote/pin).write_bytes(fetch(pin,size))
        result=subprocess.check_output([str(executable),"diff",*args[2:]],text=True)
        return result,reads,total

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("executable",type=Path);p.add_argument("local",type=Path)
    p.add_argument("local_pin");p.add_argument("remote_pin")
    p.add_argument("--host",required=True);p.add_argument("--ip",required=True);p.add_argument("--port",type=int,default=443)
    p.add_argument("--max-reads",type=int,required=True);p.add_argument("--max-bytes",type=int,required=True);p.add_argument("--ca");p.add_argument("--pack-sha256");p.add_argument("--max-pack-extra-bytes",type=int,default=1048576)
    a=p.parse_args()
    result,reads,total=reconcile(a.executable,a.local,a.local_pin,a.remote_pin,a.host,a.ip,a.port,os.environ["RASL_TOKEN"],a.max_reads,a.max_bytes,a.ca,a.pack_sha256,a.max_pack_extra_bytes)
    print(result,end="")
    import sys
    print(f"remote_gets={reads} remote_bytes={total}",file=sys.stderr)

