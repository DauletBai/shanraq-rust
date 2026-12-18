"""Compare isolated HTTP header encoding using release dependencies of the cross workspace."""
import subprocess,json,statistics
from pathlib import Path
def extract(name,start,end):
    src=Path(name).read_text()
    return src[src.index(start):src.index(end,src.index(start))]
base='previous.rs'
new='examples/shanraq-http/src/native.rs'
code='''use hyper::{StatusCode,header};
use std::{io::{self,Write},time::{SystemTime,UNIX_EPOCH,Instant}, hint::black_box};
'''
date=extract(base,'#[derive(Default)]\nstruct Date','// Reply is')
assert date==extract(new,'#[derive(Default)]\nstruct Date','// Reply is')
code+=date
for label,path in [('baseline',base),('candidate',new)]:
    code+='#[inline(never)]\n'+extract(path,'fn encode(','async fn deliver(').replace('fn encode(',f'fn {label}(')
code+='''
fn main() {
    let mut headers=hyper::HeaderMap::new();
    headers.insert(header::CONTENT_TYPE,header::HeaderValue::from_static("application/json"));
    headers.insert(header::CACHE_CONTROL,header::HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS,header::HeaderValue::from_static("nosniff"));
    let mut out=[0u8;8192];
    for round in 0..26 {
        for run in 0..2 {
            let which=(round+run)%2;
            let f=[baseline,candidate][which];
            let mut date=Date::default();
            let start=Instant::now();
            for i in 0..200000 {
                let status=[StatusCode::OK,StatusCode::CREATED, StatusCode::OK, StatusCode::BAD_REQUEST][i%4];
                let n=f(&mut out,&mut date,black_box(status),black_box(&headers),black_box(48+i%128),black_box(i%8==7)).unwrap();
                black_box(&out[..n]);
            }
            println!("{} {} {}",round,which,start.elapsed().as_nanos());
        }
    }
}
'''
Path('probe.rs').write_text(code)
deps=Path('target/release/deps')
cmd=['rustc','-O','--edition=2024','-L',f'dependency={deps}','probe.rs']
for name in ['hyper','httpdate','itoa']:
    matches=list(deps.glob(f'lib{name}-*.rlib'))
    assert len(matches)==1
    cmd+=['--extern', f'{name}={matches[0]}']
subprocess.run(cmd,check=True)
rows=[[int(n) for n in line.split()] for line in subprocess.check_output(['./probe'],text=True).splitlines()]
assert len(rows)==52
result={'iterations':200000,'warmup_pairs':2,'raw_ns':rows}
for index,label in enumerate(('baseline','candidate')):
    result[label]=statistics.median(ns/200000 for i,k,ns in rows if i>=2 and k==index)
print(json.dumps(result))
