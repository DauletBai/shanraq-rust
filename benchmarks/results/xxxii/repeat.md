# Native scheduling · paired local comparison

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T13:48:14.684332+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Baseline 964d247 5237b203c2470359aa44c6fc1b0909f399e8e8fe6daf4d724c5168da03ffdf87

Candidate 6c270463a52daedded27da731585dafc9cd287b4187777aa02e2a273c2405162

One HTTP worker per server. HTTP/1.1 loopback keep-alive, one outstanding request per client. No TLS. Cold starts with untouched sockets, warm uses 64 untimed requests. Each of six adapter orders runs twice. Rates are medians across 12 rounds. Latency is the median of round p99s. Payment uses one shared implementation with three local journals. All results are specific to this host and these payloads.

| Workload | Clients | Warmup | Transport | Median req/s | Min–max | p99 ms | vs XXXI | Faster than XXXI |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| json | 1 | 0 | XXXI Native | 48,634.7 | 40,058–49,020 | 0.0318 | — | — |
| json | 1 | 0 | XXXII Native | 48,629.4 | 39,225–49,253 | 0.0313 | -0.01% | 6/12 |
| json | 1 | 0 | XXXII Hyper | 48,238.7 | 47,061–50,126 | 0.0313 | -0.81% | 3/12 |
| json | 1 | 64 | XXXI Native | 49,056.1 | 46,832–60,636 | 0.0295 | — | — |
| json | 1 | 64 | XXXII Native | 48,415.0 | 47,084–49,274 | 0.0302 | -1.31% | 4/12 |
| json | 1 | 64 | XXXII Hyper | 48,447.1 | 47,981–61,596 | 0.0311 | -1.24% | 4/12 |
| json | 16 | 0 | XXXI Native | 195,611.4 | 158,303–201,640 | 0.1347 | — | — |
| json | 16 | 0 | XXXII Native | 197,107.8 | 172,676–200,519 | 0.1354 | +0.76% | 9/12 |
| json | 16 | 0 | XXXII Hyper | 198,411.5 | 170,732–202,449 | 0.1343 | +1.43% | 8/12 |
| json | 16 | 64 | XXXI Native | 204,921.0 | 200,438–209,641 | 0.1325 | — | — |
| json | 16 | 64 | XXXII Native | 204,537.0 | 201,553–208,346 | 0.1236 | -0.19% | 4/12 |
| json | 16 | 64 | XXXII Hyper | 206,841.6 | 193,334–210,980 | 0.1265 | +0.94% | 8/12 |
| json | 64 | 0 | XXXI Native | 189,670.8 | 181,332–193,059 | 2.0396 | — | — |
| json | 64 | 0 | XXXII Native | 188,055.7 | 171,755–196,745 | 2.2701 | -0.85% | 8/12 |
| json | 64 | 0 | XXXII Hyper | 187,875.2 | 167,464–196,100 | 2.3053 | -0.95% | 9/12 |
| json | 64 | 64 | XXXI Native | 209,711.4 | 166,284–215,501 | 0.4712 | — | — |
| json | 64 | 64 | XXXII Native | 209,685.0 | 160,304–211,762 | 0.4585 | -0.01% | 5/12 |
| json | 64 | 64 | XXXII Hyper | 210,217.6 | 166,949–216,406 | 0.4532 | +0.24% | 7/12 |
| payment | 64 | 0 | XXXI Native | 2,738.2 | 2,306–3,218 | 29.5572 | — | — |
| payment | 64 | 0 | XXXII Native | 4,495.1 | 3,678–5,341 | 17.6679 | +64.16% | 12/12 |
| payment | 64 | 0 | XXXII Hyper | 4,402.5 | 3,803–5,438 | 19.4801 | +60.78% | 12/12 |
| payment | 64 | 64 | XXXI Native | 2,854.7 | 2,538–3,124 | 26.9511 | — | — |
| payment | 64 | 64 | XXXII Native | 5,392.4 | 4,897–6,389 | 15.6139 | +88.90% | 12/12 |
| payment | 64 | 64 | XXXII Hyper | 5,468.8 | 3,372–5,867 | 15.1069 | +91.57% | 12/12 |

288 validated runs · 903,168 timed requests · 0 errors.
