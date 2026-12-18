"""Longer payment-only sensitivity check. Keep separate from the 256-transfer cases."""
import ab, json, sys
from statistics import median
ab.cases[:] = [dict(profile='payment',clients=64,mode='keep',warmup=64,count=960)]
ab.orders *= 2
if len(sys.argv)==1:
    ab.measure()
else:
    data=json.load(open(sys.argv[1]))
    assert len(data['power'])==49 and len(set(data['power']))==1 and any(src in data['power'][0] for src in ("'Battery Power'", "'AC Power'")) and 'lowpowermode=0' in data['power'][0]
    assert len(data['cases'])==1
    case=data['cases'][0]
    assert all(case[k]==v for k,v in ab.cases[0].items()) and len(case['runs'])==24
    rows=case['runs']
    for order, batch in zip(ab.orders,rows):
        assert list(batch)==list(order)
        for m in batch.values():
            s=sorted(m['samples_ns'])
            assert len(s)==960 and 0<s[0]<=s[-1]<=m['elapsed_ns'] and m['p99_ns']==s[(960*99-1)//100]
            assert m['connections']==64 and m['errors']==0 and m['checked_receipts']==1024
    print('# Longer payment check · 960 timed transfers after 64 warmups\n')
    print(data['cpu'],data['system'],data['rustc'],data['started'],data['power'][0],sep=' · ')
    print('\n64 clients · previous Native, current Native and current Shanraq Hyper · 24 balanced rounds · 69,120 timed synthetic transfers · 0 errors. Every run verified all 1,024 receipts after restart. These cases have a different duration and are reported separately.\n')
    print('| Transport | Median/s | Min–max | Median round p99 ms | New Native vs row | New Native wins |')
    print('|---|---:|---:|---:|---:|---:|')
    speed={name:[960e9/b[name]['elapsed_ns'] for b in rows] for name in ab.adapters}
    new=speed[ab.adapters[1]]
    for name,rates in speed.items():
        delta=wins='—'
        if rates is not new:
            delta=f'{median(new)/median(rates)-1:+.2%}'
            wins=f'{sum(a>b for a,b in zip(new,rates))}/24'
        print(f"| {name} | {median(rates):,.1f} | {min(rates):,.1f}–{max(rates):,.1f} | {median(b[name]['p99_ns'] for b in rows)/1e6:.4f} | {delta} | {wins} |")
