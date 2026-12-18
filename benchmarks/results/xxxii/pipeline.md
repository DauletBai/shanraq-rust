# Cross-connection probe · local HTTP/1.1

Now drawing from 'Battery Power', lowpowermode=0

Two warmed sockets. Send a 64-request burst on one, immediately time one request on the other, then drain and verify all 64 responses in order. Repeat 128 times per process. The client is Python. Times include response parsing and client scheduling. These samples are separate from throughput tests. Median of 12 round-level values in milliseconds.

| Adapter | Probe p50 | Probe p99 | Full cycle p50 | Full cycle p99 |
|---|---:|---:|---:|---:|
| XXXI Native | 0.1946 | 0.2611 | 0.3645 | 0.4485 |
| XXXII Native | 0.0509 | 0.0732 | 0.2755 | 0.3472 |
| XXXII Hyper | 0.0743 | 0.1903 | 0.2710 | 0.3719 |
