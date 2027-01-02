#!/usr/bin/env python3
"""Independent finite-state explorer mirroring Delta.tla, not a TLC execution."""
from transfer_guard import require_limits
require_limits()

from collections import deque
from itertools import product
import json

def explore(n,mutant):
    # (phase, checked, base_ok, layout_ok, target_ok, chunk_validity)
    states=[("initial",0,*v[:3],v[3:]) for v in product((False,True),repeat=n+3)]
    queue=deque(states);pred={s:None for s in states};edges=0
    while queue:
        s=queue.popleft();p,k,b,l,t,valid=s;next_states=[]
        if p=="published" and not (b and l and t and k==n and all(valid)):
            trace=[s]
            while pred[trace[-1]] is not None:trace.append(pred[trace[-1]])
            return dict(states=len(pred),edges=edges,violation=list(reversed(trace)))
        def go(phase,count=k):next_states.append((phase,count,b,l,t,valid))
        if p=="initial":go("reading" if b and l else "failed")
        if p=="reading" and k<n:go("reading",k+1) if valid[k] else go("failed")
        if p=="reading" and k==n:go("verified" if t else "failed")
        if p=="verified" or (mutant and p=="reading"):go("published")
        if p in ("initial","reading","verified"):go("failed")
        if p in ("failed","published"):go(p)
        for q in set(next_states):
            edges+=1
            if q not in pred:pred[q]=s;queue.append(q)
    return dict(states=len(pred),edges=edges,violation=None)
if __name__=="__main__":
    a=explore(3,False);b=explore(3,True)
    assert a["violation"] is None and b["violation"] is not None
    print(json.dumps(dict(normal=a,mutant=b),indent=2))
