# Native HTTP scheduling · XXXII

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · Now drawing from 'Battery Power', lowpowermode=0

Two local series, 12 balanced rounds each. All 24 rounds included. Each row compares fresh processes with one HTTP worker and one open HTTP/1.1 socket per client. Loopback only, no TLS. Cold includes opening sockets. Warm sends 64 requests outside timing. The control uses Shanraq on Hyper. The session writer allows 16 ready jobs in XXXI and 32 in both XXXII transports. The same ledger code writes synthetic payments to three local journals and verifies receipts after restart.

Median requests per second, full range, and median of per-round p99 latencies. Deltas compare the new Native median to each reference. Wins compare rates within each round.

| Workload | Clients | Start | Transport | Median/s | Range/s | p99 ms | New Native vs row | Native wins |
|---|---:|---|---|---:|---:|---:|---:|---:|
| json | 1 | cold | XXXI Native | 48,650.5 | 40,058–49,335 | 0.0314 | -0.04% | 12/24 |
| json | 1 | cold | XXXII Native | 48,629.4 | 39,225–49,253 | 0.0311 | — | — |
| json | 1 | cold | XXXII Hyper | 48,312.6 | 47,061–50,126 | 0.0311 | +0.66% | 19/24 |
| json | 1 | warm | XXXI Native | 48,921.7 | 46,832–60,636 | 0.0299 | -0.78% | 9/24 |
| json | 1 | warm | XXXII Native | 48,541.8 | 47,084–50,268 | 0.0303 | — | — |
| json | 1 | warm | XXXII Hyper | 48,493.9 | 47,981–61,596 | 0.0306 | +0.10% | 12/24 |
| json | 16 | cold | XXXI Native | 197,301.2 | 158,303–204,436 | 0.1357 | +0.22% | 13/24 |
| json | 16 | cold | XXXII Native | 197,731.2 | 172,676–201,737 | 0.1372 | — | — |
| json | 16 | cold | XXXII Hyper | 199,464.4 | 170,732–203,876 | 0.1330 | -0.87% | 10/24 |
| json | 16 | warm | XXXI Native | 205,699.9 | 197,609–222,301 | 0.1199 | -0.44% | 9/24 |
| json | 16 | warm | XXXII Native | 204,787.0 | 201,513–216,451 | 0.1211 | — | — |
| json | 16 | warm | XXXII Hyper | 208,047.7 | 193,334–212,227 | 0.1245 | -1.57% | 5/24 |
| json | 64 | cold | XXXI Native | 191,858.8 | 173,088–196,111 | 1.7169 | -1.06% | 14/24 |
| json | 64 | cold | XXXII Native | 189,830.4 | 171,755–196,745 | 1.7801 | — | — |
| json | 64 | cold | XXXII Hyper | 192,840.6 | 167,464–203,528 | 1.7984 | -1.56% | 9/24 |
| json | 64 | warm | XXXI Native | 209,039.6 | 159,975–221,522 | 0.4583 | -0.10% | 10/24 |
| json | 64 | warm | XXXII Native | 208,832.7 | 125,844–214,267 | 0.4382 | — | — |
| json | 64 | warm | XXXII Hyper | 210,131.7 | 166,949–216,406 | 0.4616 | -0.62% | 10/24 |
| payment | 64 | cold | XXXI Native | 2,625.0 | 2,277–3,218 | 29.8840 | +75.79% | 24/24 |
| payment | 64 | cold | XXXII Native | 4,614.6 | 3,678–5,345 | 17.8015 | — | — |
| payment | 64 | cold | XXXII Hyper | 4,743.2 | 3,803–5,438 | 18.9425 | -2.71% | 12/24 |
| payment | 64 | warm | XXXI Native | 2,762.8 | 2,538–3,166 | 26.8950 | +81.57% | 24/24 |
| payment | 64 | warm | XXXII Native | 5,016.2 | 4,228–6,389 | 16.6387 | — | — |
| payment | 64 | warm | XXXII Hyper | 5,210.6 | 3,372–6,016 | 15.8729 | -3.73% | 10/24 |

576 runs · 1,806,336 timed requests · 0 errors. See [first series](paired.md), [repeat](repeat.md) and [validation](verification.md).
