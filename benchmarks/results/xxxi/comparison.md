# Native HTTP response delivery · XXXI

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · Now drawing from 'Battery Power', lowpowermode=0

Two local series, 12 balanced rounds each. All 24 rounds included. Each row compares fresh processes with one HTTP worker and one open HTTP/1.1 socket per client. Loopback only, no TLS. Cold includes opening sockets. Warm sends 64 requests outside timing. The control uses Shanraq on Hyper. The same backend writes synthetic payments to three local journals and verifies receipts after restart.

Median requests per second, full range, and median of per-round p99 latencies. Deltas compare the new Native median to each reference. Wins compare rates within each round.

| Workload | Clients | Start | Transport | Median/s | Range/s | p99 ms | New Native vs row | Native wins |
|---|---:|---|---|---:|---:|---:|---:|---:|
| json | 1 | cold | XXX Native | 48,579.1 | 30,676–53,471 | 0.0300 | +0.26% | 15/24 |
| json | 1 | cold | XXXI Native | 48,706.7 | 47,525–55,368 | 0.0295 | — | — |
| json | 1 | cold | Shanraq Hyper | 48,206.9 | 35,847–59,765 | 0.0305 | +1.04% | 21/24 |
| json | 1 | warm | XXX Native | 48,606.3 | 25,882–51,120 | 0.0302 | +0.29% | 13/24 |
| json | 1 | warm | XXXI Native | 48,746.0 | 40,300–58,516 | 0.0312 | — | — |
| json | 1 | warm | Shanraq Hyper | 48,419.1 | 47,178–58,717 | 0.0292 | +0.68% | 18/24 |
| json | 16 | cold | XXX Native | 193,248.9 | 92,183–196,835 | 0.1320 | +3.27% | 22/24 |
| json | 16 | cold | XXXI Native | 199,574.9 | 144,425–203,932 | 0.1282 | — | — |
| json | 16 | cold | Shanraq Hyper | 199,962.3 | 154,887–206,613 | 0.1398 | -0.19% | 10/24 |
| json | 16 | warm | XXX Native | 199,427.9 | 193,091–203,779 | 0.1179 | +3.49% | 24/24 |
| json | 16 | warm | XXXI Native | 206,379.9 | 198,788–210,240 | 0.1175 | — | — |
| json | 16 | warm | Shanraq Hyper | 207,842.9 | 185,789–213,554 | 0.1170 | -0.70% | 5/24 |
| json | 64 | cold | XXX Native | 190,306.1 | 176,056–198,105 | 1.5030 | +1.15% | 18/24 |
| json | 64 | cold | XXXI Native | 192,490.5 | 170,415–198,169 | 1.5703 | — | — |
| json | 64 | cold | Shanraq Hyper | 195,225.8 | 178,734–201,843 | 1.4208 | -1.40% | 5/24 |
| json | 64 | warm | XXX Native | 204,346.9 | 83,695–207,939 | 0.4561 | +1.68% | 16/24 |
| json | 64 | warm | XXXI Native | 207,771.0 | 166,941–212,666 | 0.4703 | — | — |
| json | 64 | warm | Shanraq Hyper | 211,313.3 | 148,665–216,628 | 0.4169 | -1.68% | 7/24 |
| payment | 64 | cold | XXX Native | 2,902.3 | 2,153–3,478 | 27.1106 | -4.21% | 14/24 |
| payment | 64 | cold | XXXI Native | 2,780.1 | 2,113–3,433 | 27.3780 | — | — |
| payment | 64 | cold | Shanraq Hyper | 2,791.5 | 2,465–3,603 | 28.1450 | -0.41% | 13/24 |
| payment | 64 | warm | XXX Native | 2,952.1 | 2,469–3,773 | 27.8904 | -4.68% | 13/24 |
| payment | 64 | warm | XXXI Native | 2,813.8 | 2,564–3,483 | 26.5953 | — | — |
| payment | 64 | warm | Shanraq Hyper | 2,946.7 | 2,027–3,719 | 27.3431 | -4.51% | 10/24 |

576 runs · 1,806,336 timed requests · 0 errors. See [first series](paired.md), [repeat](repeat.md) and [validation](verification.md).
