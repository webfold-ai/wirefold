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
    assert len(pairs)==15
    n=len(next(iter(pairs.values())))
    blocks=defaultdict(list)
    for (pkg,a,b), rows in pairs.items():
        assert sorted(int(r["rep"]) for r in rows)==list(range(n))
        def fixed(key):
            values={int(r[key]) for r in rows}
            assert len(values)==1
            return values.pop()
        def timing(key):
            return statistics.median(int(r[key+"_us"]) for r in rows)
        assert fixed("wire")==fixed("payload")+195
        blocks[pkg].append((fixed("wire"),fixed("vcdiff"),timing("df"),timing("wf"),timing("xd"),fixed("chunks"),fixed("target"),fixed("pack_us"),fixed("encode_us")))
    all_rows=list(itertools.chain.from_iterable(blocks.values()))
    for name,data in [*blocks.items(),("total",all_rows)]:
        print(name,"totals",*(sum(col) for col in zip(*data)))
    # Two esbuild packages share upstream code. Flip the two together.
    blocks["esbuild-wasm"].extend(blocks.pop("@esbuild/linux-x64"))
    metrics=[(1,0),(4,2),(4,3)]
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
