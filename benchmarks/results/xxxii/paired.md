# Native scheduling · paired local comparison

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T13:47:46.457945+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Baseline 964d247 5237b203c2470359aa44c6fc1b0909f399e8e8fe6daf4d724c5168da03ffdf87

Candidate 6c270463a52daedded27da731585dafc9cd287b4187777aa02e2a273c2405162

One HTTP worker per server. HTTP/1.1 loopback keep-alive, one outstanding request per client. No TLS. Cold starts with untouched sockets, warm uses 64 untimed requests. Each of six adapter orders runs twice. Rates are medians across 12 rounds. Latency is the median of round p99s. Payment uses one shared implementation with three local journals. All results are specific to this host and these payloads.

| Workload | Clients | Warmup | Transport | Median req/s | Min–max | p99 ms | vs XXXI | Faster than XXXI |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| json | 1 | 0 | XXXI Native | 48,660.6 | 40,498–49,335 | 0.0314 | — | — |
| json | 1 | 0 | XXXII Native | 48,579.7 | 46,245–48,792 | 0.0311 | -0.17% | 6/12 |
| json | 1 | 0 | XXXII Hyper | 48,365.9 | 47,830–48,602 | 0.0308 | -0.61% | 3/12 |
| json | 1 | 64 | XXXI Native | 48,783.9 | 47,568–49,093 | 0.0303 | — | — |
| json | 1 | 64 | XXXII Native | 48,767.1 | 48,309–50,268 | 0.0303 | -0.03% | 5/12 |
| json | 1 | 64 | XXXII Hyper | 48,640.7 | 48,165–54,073 | 0.0301 | -0.29% | 6/12 |
| json | 16 | 0 | XXXI Native | 199,781.9 | 173,211–204,436 | 0.1377 | — | — |
| json | 16 | 0 | XXXII Native | 198,139.1 | 173,972–201,737 | 0.1391 | -0.82% | 4/12 |
| json | 16 | 0 | XXXII Hyper | 200,262.7 | 191,270–203,876 | 0.1305 | +0.24% | 6/12 |
| json | 16 | 64 | XXXI Native | 205,857.2 | 197,609–222,301 | 0.1162 | — | — |
| json | 16 | 64 | XXXII Native | 205,297.2 | 201,513–216,451 | 0.1168 | -0.27% | 5/12 |
| json | 16 | 64 | XXXII Hyper | 209,335.3 | 198,521–212,227 | 0.1193 | +1.69% | 9/12 |
| json | 64 | 0 | XXXI Native | 193,906.9 | 173,088–196,111 | 1.5354 | — | — |
| json | 64 | 0 | XXXII Native | 190,723.9 | 182,541–196,565 | 1.6293 | -1.64% | 6/12 |
| json | 64 | 0 | XXXII Hyper | 194,027.6 | 181,875–203,528 | 1.6639 | +0.06% | 6/12 |
| json | 64 | 64 | XXXI Native | 208,518.7 | 159,975–221,522 | 0.4511 | — | — |
| json | 64 | 64 | XXXII Native | 208,197.4 | 125,844–214,267 | 0.4281 | -0.15% | 5/12 |
| json | 64 | 64 | XXXII Hyper | 210,131.7 | 168,927–215,406 | 0.4695 | +0.77% | 7/12 |
| payment | 64 | 0 | XXXI Native | 2,602.6 | 2,277–2,942 | 29.8840 | — | — |
| payment | 64 | 0 | XXXII Native | 4,656.8 | 4,002–5,345 | 17.9129 | +78.93% | 12/12 |
| payment | 64 | 0 | XXXII Hyper | 4,829.7 | 4,556–5,332 | 16.6744 | +85.57% | 12/12 |
| payment | 64 | 64 | XXXI Native | 2,745.7 | 2,637–3,166 | 26.5305 | — | — |
| payment | 64 | 64 | XXXII Native | 4,868.3 | 4,228–5,126 | 18.0015 | +77.31% | 12/12 |
| payment | 64 | 64 | XXXII Hyper | 4,821.0 | 4,556–6,016 | 17.2842 | +75.59% | 12/12 |

288 validated runs · 903,168 timed requests · 0 errors.
