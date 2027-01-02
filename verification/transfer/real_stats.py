"""Paired summaries. Timing repetitions are not independent revisions."""
from transfer_guard import require_limits
require_limits()

import csv
import itertools
import math
import statistics
import sys
from collections import defaultdict

def summarize(path):
    pairs = defaultdict(list)
    for row in csv.DictReader(open(path)):
        pairs[row["pkg"], row["old"], row["new"]].append(row)
    from real import sources, original
    expanded = any(p not in original for p,_,_ in pairs)
    expected = {(p,a,b) for p,_,vs in sources if expanded or p in original
                for a,b in zip(vs,vs[1:])}
    assert set(pairs) == expected
    n=len(next(iter(pairs.values())))
    blocks=defaultdict(list)
    baseline=[]
    for (pkg,a,b), rows in pairs.items():
        assert sorted(int(r["rep"]) for r in rows)==list(range(n))
        def fixed(key):
            values={int(r[key]) for r in rows}
            assert len(values)==1
            return values.pop()
        def timing(key):
            values = [int(r[key+"_us"]) for r in rows if r[key+"_us"]]
            assert len(values) == (7 if expanded and key in ("pack","encode","direct_pack") else n)
            return statistics.median(values)
        assert fixed("wire")==fixed("payload")+195
        blocks[pkg].append((fixed("wire"),fixed("vcdiff"),timing("df"),timing("wf"),timing("xd"),fixed("chunks"),fixed("target"),timing("pack"),timing("encode"),timing("direct_pack") if expanded else 0))
        if pkg in original:
            baseline.append(blocks[pkg][-1])
    all_rows=list(itertools.chain.from_iterable(blocks.values()))
    for name,data in [*blocks.items(),("original",baseline),("total",all_rows)]:
        print(name,"totals",*(sum(col) for col in zip(*data)))
    # Flip all builds of esbuild together.
    for pkg in list(blocks):
        if pkg.startswith("@esbuild/"):
            blocks["esbuild-wasm"].extend(blocks.pop(pkg))
    metrics=[(1,0),(4,2),(4,3)]
    if expanded:
        metrics.extend([(8,7),(8,9)])
    scores=[]
    for i,j in metrics:
        ratios=[row[i]/row[j] for row in all_rows]
        print(i,j,"wins",sum(r>1 for r in ratios),"median ratio",statistics.median(ratios))
        scores.append([statistics.mean(math.log(row[i]/row[j]) for row in group)
                       for group in blocks.values()])
    # Exact two-sided max statistic under independent family sign symmetry.
    def statistic(sample,signs):
        scale=math.sqrt(sum(x*x for x in sample))
        return abs(sum(x*y for x,y in zip(sample,signs)))/scale if scale else 0
    null=[max(statistic(v,s) for v in scores)
          for s in itertools.product([-1,1],repeat=len(blocks))]
    for v in scores:
        observed=statistic(v,[1]*len(blocks))
        print("family-adjusted p",sum(value>=observed-1e-12 for value in null)/len(null))

if __name__=="__main__":
    summarize(sys.argv[1])
