# Native response delivery · paired local comparison

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T14:30:12.236043+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Baseline 5632ca5 eba809d854a90a86be65ce4edb3c26910df69806f9bca4ab7e3d1d60879e8f15

Candidate d489fb76ef8b34f5aecc1f472bc900aae7d8cce08b9fe4cb7c41b27b7f1d7c25

One HTTP worker per server. HTTP/1.1 loopback keep-alive, one outstanding request per client. No TLS. Cold starts with untouched sockets, warm uses 64 untimed requests. Each of six adapter orders runs twice. Rates are medians across 12 rounds. Latency is the median of round p99s. Payment uses one shared implementation with three local journals. All results are specific to this host and these payloads.

| Workload | Clients | Warmup | Transport | Median req/s | Min–max | p99 ms | vs XXXIII | Faster than XXXIII |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| json | 1 | 0 | XXXIII Native | 48,425.5 | 39,845–48,825 | 0.0301 | — | — |
| json | 1 | 0 | XXXIV Native | 48,319.2 | 47,743–54,239 | 0.0307 | -0.22% | 6/12 |
| json | 1 | 0 | XXXIV Hyper | 48,169.9 | 47,713–49,738 | 0.0304 | -0.53% | 2/12 |
| json | 1 | 64 | XXXIII Native | 48,757.3 | 38,327–70,190 | 0.0291 | — | — |
| json | 1 | 64 | XXXIV Native | 48,527.1 | 47,900–68,884 | 0.0294 | -0.47% | 3/12 |
| json | 1 | 64 | XXXIV Hyper | 48,424.2 | 47,235–59,369 | 0.0294 | -0.68% | 2/12 |
| json | 16 | 0 | XXXIII Native | 200,400.8 | 197,717–204,579 | 0.1238 | — | — |
| json | 16 | 0 | XXXIV Native | 202,083.9 | 191,205–205,128 | 0.1332 | +0.84% | 8/12 |
| json | 16 | 0 | XXXIV Hyper | 199,531.6 | 119,433–205,489 | 0.1303 | -0.43% | 6/12 |
| json | 16 | 64 | XXXIII Native | 206,709.2 | 200,746–223,357 | 0.1170 | — | — |
| json | 16 | 64 | XXXIV Native | 207,471.3 | 199,348–225,029 | 0.1149 | +0.37% | 8/12 |
| json | 16 | 64 | XXXIV Hyper | 207,849.8 | 203,176–215,114 | 0.1145 | +0.55% | 9/12 |
| json | 64 | 0 | XXXIII Native | 190,251.1 | 164,889–198,442 | 1.7245 | — | — |
| json | 64 | 0 | XXXIV Native | 193,687.2 | 186,654–202,911 | 1.7130 | +1.81% | 9/12 |
| json | 64 | 0 | XXXIV Hyper | 192,212.1 | 186,001–197,606 | 1.7461 | +1.03% | 6/12 |
| json | 64 | 64 | XXXIII Native | 211,273.4 | 146,616–215,886 | 0.4156 | — | — |
| json | 64 | 64 | XXXIV Native | 211,578.9 | 183,671–215,993 | 0.4210 | +0.14% | 8/12 |
| json | 64 | 64 | XXXIV Hyper | 210,466.0 | 181,060–214,715 | 0.4459 | -0.38% | 5/12 |
| payment | 64 | 0 | XXXIII Native | 5,108.5 | 4,331–6,278 | 17.9024 | — | — |
| payment | 64 | 0 | XXXIV Native | 4,932.8 | 3,918–6,133 | 17.6345 | -3.44% | 4/12 |
| payment | 64 | 0 | XXXIV Hyper | 5,191.7 | 4,166–5,718 | 16.7651 | +1.63% | 4/12 |
| payment | 64 | 64 | XXXIII Native | 5,246.1 | 4,651–5,923 | 15.8740 | — | — |
| payment | 64 | 64 | XXXIV Native | 5,016.4 | 3,615–6,125 | 16.1455 | -4.38% | 5/12 |
| payment | 64 | 64 | XXXIV Hyper | 5,050.3 | 4,817–5,687 | 16.6610 | -3.73% | 5/12 |

288 validated runs · 903,168 timed requests · 0 errors.
