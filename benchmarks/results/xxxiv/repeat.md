# Native response delivery · paired local comparison

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T14:30:38.971894+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Baseline 5632ca5 eba809d854a90a86be65ce4edb3c26910df69806f9bca4ab7e3d1d60879e8f15

Candidate d489fb76ef8b34f5aecc1f472bc900aae7d8cce08b9fe4cb7c41b27b7f1d7c25

One HTTP worker per server. HTTP/1.1 loopback keep-alive, one outstanding request per client. No TLS. Cold starts with untouched sockets, warm uses 64 untimed requests. Each of six adapter orders runs twice. Rates are medians across 12 rounds. Latency is the median of round p99s. Payment uses one shared implementation with three local journals. All results are specific to this host and these payloads.

| Workload | Clients | Warmup | Transport | Median req/s | Min–max | p99 ms | vs XXXIII | Faster than XXXIII |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| json | 1 | 0 | XXXIII Native | 48,595.7 | 39,748–50,483 | 0.0301 | — | — |
| json | 1 | 0 | XXXIV Native | 48,535.7 | 48,110–61,179 | 0.0296 | -0.12% | 6/12 |
| json | 1 | 0 | XXXIV Hyper | 48,220.3 | 47,004–48,531 | 0.0294 | -0.77% | 2/12 |
| json | 1 | 64 | XXXIII Native | 48,680.5 | 33,901–49,048 | 0.0292 | — | — |
| json | 1 | 64 | XXXIV Native | 48,760.6 | 47,901–49,732 | 0.0288 | +0.16% | 6/12 |
| json | 1 | 64 | XXXIV Hyper | 48,137.4 | 46,114–48,729 | 0.0292 | -1.12% | 3/12 |
| json | 16 | 0 | XXXIII Native | 200,152.1 | 191,397–203,355 | 0.1215 | — | — |
| json | 16 | 0 | XXXIV Native | 200,834.2 | 183,383–205,210 | 0.1171 | +0.34% | 9/12 |
| json | 16 | 0 | XXXIV Hyper | 200,516.5 | 196,601–203,866 | 0.1205 | +0.18% | 4/12 |
| json | 16 | 64 | XXXIII Native | 207,368.8 | 130,063–209,116 | 0.1143 | — | — |
| json | 16 | 64 | XXXIV Native | 209,405.4 | 179,801–212,445 | 0.1108 | +0.98% | 11/12 |
| json | 16 | 64 | XXXIV Hyper | 209,862.2 | 203,945–212,493 | 0.1089 | +1.20% | 11/12 |
| json | 64 | 0 | XXXIII Native | 189,117.0 | 180,729–199,371 | 2.3566 | — | — |
| json | 64 | 0 | XXXIV Native | 190,508.0 | 180,227–201,837 | 2.2134 | +0.74% | 9/12 |
| json | 64 | 0 | XXXIV Hyper | 189,568.2 | 179,715–198,834 | 2.3493 | +0.24% | 7/12 |
| json | 64 | 64 | XXXIII Native | 211,956.0 | 151,087–216,447 | 0.4042 | — | — |
| json | 64 | 64 | XXXIV Native | 211,942.0 | 180,925–217,463 | 0.3987 | -0.01% | 7/12 |
| json | 64 | 64 | XXXIV Hyper | 212,653.5 | 163,584–217,773 | 0.4201 | +0.33% | 9/12 |
| payment | 64 | 0 | XXXIII Native | 4,870.0 | 3,485–5,590 | 17.5024 | — | — |
| payment | 64 | 0 | XXXIV Native | 4,757.8 | 4,226–5,940 | 17.6193 | -2.30% | 6/12 |
| payment | 64 | 0 | XXXIV Hyper | 4,993.5 | 4,297–6,888 | 16.6588 | +2.54% | 6/12 |
| payment | 64 | 64 | XXXIII Native | 5,440.4 | 4,837–5,689 | 18.3680 | — | — |
| payment | 64 | 64 | XXXIV Native | 5,258.6 | 4,400–6,106 | 16.6349 | -3.34% | 5/12 |
| payment | 64 | 64 | XXXIV Hyper | 5,094.7 | 4,329–6,474 | 17.2671 | -6.35% | 5/12 |

288 validated runs · 903,168 timed requests · 0 errors.
