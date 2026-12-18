# Native HTTP response delivery · XXXIV

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · Now drawing from 'Battery Power', lowpowermode=0

Two local series, 12 balanced rounds each. All 24 rounds included. Each row compares fresh processes with one HTTP worker and one open HTTP/1.1 socket per client. Loopback only, no TLS. Cold includes opening sockets. Warm sends 64 requests outside timing. The control uses Shanraq on Hyper. All three participants use the same adaptive writer with a maximum of 48 jobs and two persistent journal workers. The same ledger code writes synthetic payments to three local journals and verifies receipts after restart.

Median requests per second, full range, and median of per-round p99 latencies. Deltas compare the new Native median to each reference. Wins compare rates within each round.

| Workload | Clients | Start | Transport | Median/s | Range/s | p99 ms | New Native vs row | Native wins |
|---|---:|---|---|---:|---:|---:|---:|---:|
| json | 1 | cold | XXXIII Native | 48,555.6 | 39,748–50,483 | 0.0301 | -0.10% | 12/24 |
| json | 1 | cold | XXXIV Native | 48,509.3 | 47,743–61,179 | 0.0301 | — | — |
| json | 1 | cold | XXXIV Hyper | 48,169.9 | 47,004–49,738 | 0.0302 | +0.70% | 19/24 |
| json | 1 | warm | XXXIII Native | 48,718.6 | 33,901–70,190 | 0.0291 | -0.08% | 9/24 |
| json | 1 | warm | XXXIV Native | 48,679.8 | 47,900–68,884 | 0.0292 | — | — |
| json | 1 | warm | XXXIV Hyper | 48,280.6 | 46,114–59,369 | 0.0293 | +0.83% | 21/24 |
| json | 16 | cold | XXXIII Native | 200,354.8 | 191,397–204,579 | 0.1215 | +0.62% | 17/24 |
| json | 16 | cold | XXXIV Native | 201,597.0 | 183,383–205,210 | 0.1209 | — | — |
| json | 16 | cold | XXXIV Hyper | 199,934.7 | 119,433–205,489 | 0.1276 | +0.83% | 16/24 |
| json | 16 | warm | XXXIII Native | 207,163.9 | 130,063–223,357 | 0.1153 | +0.79% | 19/24 |
| json | 16 | warm | XXXIV Native | 208,799.0 | 179,801–225,029 | 0.1145 | — | — |
| json | 16 | warm | XXXIV Hyper | 208,827.4 | 203,176–215,114 | 0.1123 | -0.01% | 13/24 |
| json | 64 | cold | XXXIII Native | 190,251.1 | 164,889–199,371 | 2.0842 | +1.46% | 18/24 |
| json | 64 | cold | XXXIV Native | 193,020.7 | 180,227–202,911 | 1.8658 | — | — |
| json | 64 | cold | XXXIV Hyper | 190,577.1 | 179,715–198,834 | 1.8168 | +1.28% | 16/24 |
| json | 64 | warm | XXXIII Native | 211,674.7 | 146,616–216,447 | 0.4121 | +0.13% | 15/24 |
| json | 64 | warm | XXXIV Native | 211,942.0 | 180,925–217,463 | 0.4076 | — | — |
| json | 64 | warm | XXXIV Hyper | 211,285.0 | 163,584–217,773 | 0.4400 | +0.31% | 15/24 |
| payment | 64 | cold | XXXIII Native | 5,000.4 | 3,485–6,278 | 17.5500 | -3.85% | 10/24 |
| payment | 64 | cold | XXXIV Native | 4,807.8 | 3,918–6,133 | 17.6193 | — | — |
| payment | 64 | cold | XXXIV Hyper | 5,102.7 | 4,166–6,888 | 16.7651 | -5.78% | 8/24 |
| payment | 64 | warm | XXXIII Native | 5,313.7 | 4,651–5,923 | 16.5038 | -4.08% | 10/24 |
| payment | 64 | warm | XXXIV Native | 5,096.8 | 3,615–6,125 | 16.3436 | — | — |
| payment | 64 | warm | XXXIV Hyper | 5,062.9 | 4,329–6,474 | 16.9119 | +0.67% | 10/24 |

576 runs · 1,806,336 timed requests · 0 errors. See [first series](paired.md), [repeat](repeat.md) and [validation](verification.md).
