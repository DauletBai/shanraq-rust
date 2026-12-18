"""Two warmed loopback sockets. Measure a probe behind a burst on another connection."""
import itertools, json, os, pathlib, runpy, socket, sys, tempfile, time
from statistics import median

names = ['XXXI Native', 'XXXII Native', 'XXXII Hyper']
orders = list(itertools.permutations(names))*2

def one(server, kind, sandbox):
    with tempfile.TemporaryDirectory(prefix='schedule-') as temp:
        api=sandbox({'shanraq-http':str(server.resolve())},pathlib.Path(temp))
        api.env.update(CROSS_ADAPTER=kind,CROSS_PROFILE='json',CROSS_MODE='keep')
        try:
            api.start(None)
            host,port=api.addr.split(':')
            assert host=='127.0.0.1'
            def connect():
                return socket.create_connection((host,int(port)),timeout=3)
            with connect() as hot, connect() as probe, hot.makefile('rb') as a, probe.makefile('rb') as b:
                for s in (hot,probe):
                    s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                def get(i):
                    return f'GET /v1/receipts/{i} HTTP/1.1\r\nHost: {api.addr}\r\n\r\n'.encode()
                def read(stream,i):
                    assert stream.readline().startswith(b'HTTP/1.1 200 ')
                    n=None
                    while True:
                        line=stream.readline()
                        assert line
                        if line==b'\r\n': break
                        if line.lower().startswith(b'content-length:'): n=int(line.split(b':')[1])
                    assert n and n<128
                    assert json.loads(stream.read(n))==dict(sequence=i,amount_minor=i%100,currency='KZT')
                for s,r in [(hot,a),(probe,b)]:
                    s.sendall(get(1))
                    read(r,1)
                burst=b''.join(get(i) for i in range(1,65))
                single=get(99)
                rows=[]
                for _ in range(128):
                    start=time.perf_counter_ns()
                    hot.sendall(burst)
                    begin=time.perf_counter_ns()
                    probe.sendall(single)
                    read(b,99)
                    end=time.perf_counter_ns()
                    for i in range(1,65): read(a,i)
                    rows.append([end-begin,time.perf_counter_ns()-start])
                return rows
        finally:
            api.stop()

def measure():
    cross=runpy.run_path(str(pathlib.Path('benchmarks/cross/run.py').resolve()))
    rows=[]
    states=[]
    for order in orders:
        states.append(cross['power']())
        rows.append({name:one(pathlib.Path('base' if name==names[0] else 'target/release','shanraq-cross'),
                              'shanraq' if name==names[2] else 'native',cross['Sandbox']) for name in order})
        states.append(cross['power']())
    assert len(set(states))==1 and 'lowpowermode=0' in states[0]
    print(json.dumps(dict(rounds=rows,power=states)))

def report(data):
    runs=data['rounds']
    assert len(runs)==12 and all(list(row)==list(order) for row,order in zip(runs,orders))
    print('# Cross-connection probe · local HTTP/1.1\n')
    print(data['power'][0], '\n')
    print('Two warmed sockets. Send a 64-request burst on one, immediately time one request on the other, then drain and verify all 64 responses in order. Repeat 128 times per process. The client is Python. Times include response parsing and client scheduling. These samples are separate from throughput tests. Median of 12 round-level values in milliseconds.\n')
    print('| Adapter | Probe p50 | Probe p99 | Full cycle p50 | Full cycle p99 |')
    print('|---|---:|---:|---:|---:|')
    for name in names:
        times=[r[name] for r in runs]
        assert all(len(a)==128 and all(0<probe<full for probe,full in a) for a in times)
        cells=[median(sorted(row[k] for row in a)[(128*q-1)//100] for a in times)/1e6 for k in (0,1) for q in (50,99)]
        print('|',name,'|',' | '.join(f'{n:.4f}' for n in cells),'|')
if __name__=='__main__':
    if len(sys.argv)>1: report(json.load(open(sys.argv[1])))
    else: measure()
