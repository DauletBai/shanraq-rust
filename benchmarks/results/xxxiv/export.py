"""Emit the compact web table from the two paired series and the longer check."""
import json
from pathlib import Path
a,b,c=(json.loads(Path(f+'.json').read_text()) for f in ('paired','repeat','longer'))
for key in ('baseline','baseline_source','candidate_source','hashes','system','cpu','rustc'):
    assert a[key]==b[key]==c[key]
assert len(set(a['power']+b['power']+c['power']))==1
cases=[]
def add(x,rows):
    def point(run,name):
        value=run[name]
        assert value['errors']==0
        return {'elapsed':value['elapsed_ns'],'p99':value['p99_ns']}
    assert len(rows)==24
    cases.append(dict(profile={'json':'JSON','payment':'Payments'}[x['profile']], clients=x['clients'], count=x['count'], warmup=x['warmup'],
        rounds=[dict(before=point(row,'XXXIII Native'),after=point(row,'XXXIV Native')) for row in rows]))
for first,second in zip(a['cases'],b['cases'],strict=True):
    assert all(first[k]==second[k] for k in ['profile','clients','warmup','count','mode'])
    add(first,first['runs']+second['runs'])
add(c['cases'][0],c['cases'][0]['runs'])
report=dict(before="XXXIII",after="XXXIV",units="ns",cpu=a["cpu"],power=a["power"][0],
            baseline_source=a["baseline_source"],candidate_source=a["candidate_source"],cases=cases)
print(json.dumps(report,separators=(',',':')))
