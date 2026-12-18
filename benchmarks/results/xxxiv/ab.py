"""Local paired experiment. Run in a clean candidate archive with base/shanraq-cross built at 5632ca5 and the candidate in target/release."""
import datetime, hashlib, itertools, json, pathlib, platform, runpy, subprocess, sys
from statistics import median
from pathlib import Path

adapters = ['XXXIII Native', 'XXXIV Native', 'XXXIV Hyper']
orders = list(itertools.permutations(adapters))
orders += orders[::-1]
cases = [dict(profile=p, clients=c, warmup=w, count=4096 if p=='json' else 256, mode='keep')
         for p in ['json','payment'] for c in ([1, 16, 64] if p=='json' else [64]) for w in [0,64]]

def measure():
    cross = runpy.run_path(str(Path('benchmarks/cross/run.py').resolve()))
    binaries = {name: {'load': str(Path('target/release/load').resolve()),
                       'shanraq-http': str(Path('base' if name==adapters[0] else 'target/release',
                                                'shanraq-cross').resolve())} for name in adapters}
    def sha(path):
        return hashlib.sha256(Path(path).read_bytes()).hexdigest()
    def hashes():
        return {name: {k:sha(v) for k,v in bins.items()} for name,bins in binaries.items()}
    result = dict(baseline='5632ca5',baseline_source='eba809d854a90a86be65ce4edb3c26910df69806f9bca4ab7e3d1d60879e8f15',
                  candidate_source=cross['fingerprint'](), hashes=hashes(), power=[], cases=cases,
                  system=platform.platform(), cpu=subprocess.check_output(['sysctl','-n','machdep.cpu.brand_string'],text=True).strip(),
                  rustc=subprocess.check_output(['rustc','-V'],text=True).strip(), started=datetime.datetime.now(datetime.timezone.utc).isoformat())
    def ac():
        state = cross['power']()
        cross['require'](any(src in state for src in ("'Battery Power'", "'AC Power'")) and (not result["power"] or result["power"][0]==state) and "lowpowermode=0" in state, "Power changed")
        result['power'].append(state)
    def sample(name,case,probe=False):
        return cross['sample'](binaries[name],'shanraq' if name==adapters[-1] else 'native',case,probe)
    ac()
    for profile in ('json','payment'):
        rows=[sample(n,dict(profile=profile,clients=1,warmup=0,count=1,mode='keep'),True) for n in adapters]
        cross['require'](rows[0]==rows[1]==rows[2], 'preflight mismatch')
    for row in cases:
        row['runs']=[]
    for i,order in enumerate(orders):
        for case in (cases if i%2==0 else cases[::-1]):
            ac()
            case['runs'].append({name:sample(name,case) for name in order})
            ac()
        print(f"Verified {i+1}/{len(orders)}", file=sys.stderr, flush=True)
    cross['require'](result['hashes']==hashes() and result['candidate_source']==cross['fingerprint'](), 'inputs changed')
    print(json.dumps(result,separators=(',',':'),allow_nan=False))

def report(data):
    assert len(data['power'])==193 and len(set(data['power']))==1 and all(any(src in p for src in ("'Battery Power'", "'AC Power'")) and "lowpowermode=0" in p for p in data['power'])
    assert len(data['cases'])==len(cases)
    assert len(set(v['load'] for v in data['hashes'].values()))==1
    assert len(set(v['shanraq-http'] for v in data['hashes'].values()))==2
    print('# Native response delivery · paired local comparison\n')
    print(data['cpu'],data['system'],data['rustc'],data['started'],data['power'][0],sep=' · ')
    print('\nBaseline',data['baseline'],data['baseline_source'],'\n\nCandidate',data['candidate_source'])
    print('\nOne HTTP worker per server. HTTP/1.1 loopback keep-alive, one outstanding request per client. No TLS. Cold starts with untouched sockets, warm uses 64 untimed requests. Each of six adapter orders runs twice. Rates are medians across 12 rounds. Latency is the median of round p99s. Payment uses one shared implementation with three local journals. All results are specific to this host and these payloads.\n')
    print('| Workload | Clients | Warmup | Transport | Median req/s | Min–max | p99 ms | vs XXXIII | Faster than XXXIII |')
    print('|---|---:|---:|---|---:|---:|---:|---:|---:|')
    count=0
    for ref,row in zip(cases,data['cases']):
        assert all(ref[k]==row[k] for k in ref) and len(row['runs'])==12
        n=row['count']
        for order,r in zip(orders,row['runs']):
            assert list(r)==list(order)
        for name in adapters:
            rates=[]; pct=[]
            for batch in row['runs']:
                m=batch[name]
                s=sorted(m['samples_ns'])
                assert m['errors']==0 and m['connections']==row['clients'] and len(s)==n and 0<s[0]<=s[-1]<=m['elapsed_ns']
                assert all(s[(n*p-1)//100]==m[f'p{p}_ns'] for p in [50,95,99])
                if row['profile']=='payment': assert m['checked_receipts']==n+row['warmup']
                rates.append(1e9*n/m['elapsed_ns']); pct.append(m['p99_ns']/1e6)
                count+=n
            if name==adapters[0]: base=rates
            delta=f"{median(rates)/median(base)-1:+.2%}" if name!=adapters[0] else '—'
            wins=str(sum(a>b for a,b in zip(rates,base)))+'/12' if name!=adapters[0] else '—'
            print(f"| {row['profile']} | {row['clients']} | {row['warmup']} | {name} | {median(rates):,.1f} | {min(rates):,.0f}–{max(rates):,.0f} | {median(pct):.4f} | {delta} | {wins} |")
    print(f'\n288 validated runs · {count:,} timed requests · 0 errors.')
if __name__=='__main__':
    if len(sys.argv)>1: report(json.loads(Path(sys.argv[1]).read_text()))
    else: measure()
