"""Summarize the six independent instrumented runs per version."""
import json
from pathlib import Path
from statistics import median

print('# Native stage samples · diagnostic builds\n')
print('Six cold 64-client sessions per build. 1,024 synthetic payments per session, no warmup. Each cell shows the median of six run-level statistics. Percentiles use nearest ranks. Queue and socket delivery are per request, submission is per group, and parallel local journal work is nested within submission for groups of at least two. Percentiles cannot be added. These runs are separate from the release comparison.\n')
print('| Build | Groups per session | Stage | p50 ms | p99 ms |')
print('|---|---:|---|---:|---:|')
for tag,limit in [('before',16),('final',32)]:
    inputs=[json.loads(Path(f'{tag}-{n}.json').read_text()) for n in range(1,7)]
    groups=[data['stages']['group_size'] for data in inputs]
    assert all(sum(g)==1024 and min(g)>0 and max(g)<=limit for g in groups)
    for stage in ('queue_ns','submit_ns','local_batch_ns','native_delivery_ns','client'):
        arrays=[sorted(r['client']['samples_ns'] if stage=='client' else r['stages'][stage]) for r in inputs]
        for a,g in zip(arrays,groups):
            expected={'submit_ns':len(g),'local_batch_ns':sum(v>1 for v in g)}.get(stage,1024)
            assert len(a)==expected and min(a)>=0
        def quantile(p):
            return median(a[(p*len(a)-1)//100] for a in arrays)/1e6
        print(f"| {tag} | {median(map(len,groups)):.0f} | {stage} | {quantile(50):.4f} | {quantile(99):.4f} |")
