"""Re-verify and summarize both complete paired series from this folder."""
import io, json
from contextlib import redirect_stdout
from pathlib import Path
from statistics import median
import ab

runs = [json.loads(Path(name+'.json').read_text()) for name in ['paired','repeat']]
for data in runs:
    with redirect_stdout(io.StringIO()):
        ab.report(data)
for key in ('baseline','baseline_source','candidate_source','hashes','system','cpu','rustc','power'):
    assert runs[0][key] == runs[1][key]
print('# Native HTTP response delivery · XXXIV\n')
print(runs[0]['cpu'],runs[0]['system'],runs[0]['rustc'],runs[0]['power'][0],sep=' · ')
print('\nTwo local series, 12 balanced rounds each. All 24 rounds included. Each row compares fresh processes with one HTTP worker and one open HTTP/1.1 socket per client. Loopback only, no TLS. Cold includes opening sockets. Warm sends 64 requests outside timing. The control uses Shanraq on Hyper. All three participants use the same adaptive writer with a maximum of 48 jobs and two persistent journal workers. The same ledger code writes synthetic payments to three local journals and verifies receipts after restart.\n')
print('Median requests per second, full range, and median of per-round p99 latencies. Deltas compare the new Native median to each reference. Wins compare rates within each round.\n')
print('| Workload | Clients | Start | Transport | Median/s | Range/s | p99 ms | New Native vs row | Native wins |')
print('|---|---:|---|---|---:|---:|---:|---:|---:|')
count = total = 0
for a,b in zip(*(r['cases'] for r in runs)):
    rows=a['runs']+b['runs']
    count+=len(rows)*3
    total+=len(rows)*3*a['count']
    def rates(n):
        return [a['count']*1e9/r[n]['elapsed_ns'] for r in rows]
    new=rates(ab.adapters[1])
    for n in ab.adapters:
        speed=rates(n)
        p99=median(r[n]['p99_ns'] for r in rows)/1e6
        delta=wins='—'
        if n!=ab.adapters[1]:
            delta=f'{median(new)/median(speed)-1:+.2%}'
            wins=f'{sum(x>y for x,y in zip(new,speed))}/24'
        print(f"| {a['profile']} | {a['clients']} | {'warm' if a['warmup'] else 'cold'} | {n} | {median(speed):,.1f} | {min(speed):,.0f}–{max(speed):,.0f} | {p99:.4f} | {delta} | {wins} |")
print(f'\n{count:,} runs · {total:,} timed requests · 0 errors. See [first series](paired.md), [repeat](repeat.md) and [validation](verification.md).')
