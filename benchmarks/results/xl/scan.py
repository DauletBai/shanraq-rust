"""Extract just the delimiter and CRLF checks for a local CPU diagnostic."""
import sys
from pathlib import Path

def read(name):
    return Path(name+'/examples/shanraq-http/src/native.rs').read_text()
a=read(sys.argv[1])
b=read(sys.argv[2])
s='''use std::hint::black_box;
type StatusCode=u16;
const BAD:StatusCode=400;
fn before(data:&[u8])->Result<Option<usize>,StatusCode>{
    let Some(i) = data.windows(4).position(|w| w == b"\\r\\n\\r\\n") else {return Ok(None);};
    let head=&data[..i+4];
'''+a[a.index('    if head.starts_with'):a.index('    let mut raw =')]+'''    Ok(Some(i+4))
}
'''+b[b.index('fn head_end'):b.index('// head_end has')]+r'''
fn main(){
    for len in [0,128,1024,7900] {
        let head=format!("GET /v1/receipts/42 HTTP/1.1\r\nHost: 127.0.0.1:1234\r\nX-Pad: {}\r\n\r\n","x".repeat(len));
        let n=30_000_000/head.len();
        for r in 0..12 {
            for candidate in [r%2==0,r%2!=0] {
                let data=head.as_bytes();
                let start=std::time::Instant::now();
                if candidate {
                    for _ in 0..n {black_box(head_end(black_box(data),&mut 0)).unwrap();}
                } else {
                    for _ in 0..n {black_box(before(black_box(data))).unwrap();}
                }
                println!("{} {} {}",data.len(),candidate,start.elapsed().as_nanos() as f64/n as f64);
            }
        }
    }
}'''
sys.stdout.write(s)
