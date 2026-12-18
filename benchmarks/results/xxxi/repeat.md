# Native response delivery · paired local comparison

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T13:32:51.743450+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Baseline 7e2839b 0b3faca46c5f113ef72f0438d7c2f44b3144d2022416597f3233d67ee7d87cb5

Candidate 5237b203c2470359aa44c6fc1b0909f399e8e8fe6daf4d724c5168da03ffdf87

One HTTP worker per server. HTTP/1.1 loopback keep-alive, one outstanding request per client. No TLS. Cold starts with untouched sockets, warm uses 64 untimed requests. Each of six adapter orders runs twice. Rates are medians across 12 rounds. Latency is the median of round p99s. Payment uses one shared implementation with three local journals. All results are specific to this host and these payloads.

| Workload | Clients | Warmup | Transport | Median req/s | Min–max | p99 ms | vs XXX | Faster than XXX |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| json | 1 | 0 | XXX Native | 48,489.2 | 40,300–49,815 | 0.0299 | — | — |
| json | 1 | 0 | XXXI Native | 48,662.8 | 48,260–50,429 | 0.0293 | +0.36% | 9/12 |
| json | 1 | 0 | Shanraq Hyper | 48,206.9 | 35,847–48,593 | 0.0305 | -0.58% | 3/12 |
| json | 1 | 64 | XXX Native | 48,640.9 | 47,721–51,120 | 0.0308 | — | — |
| json | 1 | 64 | XXXI Native | 48,648.4 | 40,300–49,181 | 0.0312 | +0.02% | 5/12 |
| json | 1 | 64 | Shanraq Hyper | 48,232.7 | 47,178–48,789 | 0.0297 | -0.84% | 3/12 |
| json | 16 | 0 | XXX Native | 192,251.6 | 186,019–196,835 | 0.1365 | — | — |
| json | 16 | 0 | XXXI Native | 199,169.4 | 191,857–202,565 | 0.1276 | +3.60% | 11/12 |
| json | 16 | 0 | Shanraq Hyper | 198,488.4 | 178,095–206,613 | 0.1412 | +3.24% | 11/12 |
| json | 16 | 64 | XXX Native | 199,329.0 | 193,091–203,504 | 0.1251 | — | — |
| json | 16 | 64 | XXXI Native | 205,623.3 | 198,948–209,250 | 0.1175 | +3.16% | 12/12 |
| json | 16 | 64 | Shanraq Hyper | 206,046.1 | 185,789–211,560 | 0.1199 | +3.37% | 11/12 |
| json | 64 | 0 | XXX Native | 188,639.8 | 176,056–193,281 | 1.5303 | — | — |
| json | 64 | 0 | XXXI Native | 191,417.3 | 180,808–196,145 | 1.6557 | +1.47% | 11/12 |
| json | 64 | 0 | Shanraq Hyper | 195,407.5 | 178,734–197,964 | 1.3629 | +3.59% | 11/12 |
| json | 64 | 64 | XXX Native | 204,346.9 | 83,695–206,732 | 0.4275 | — | — |
| json | 64 | 64 | XXXI Native | 208,046.8 | 166,941–212,611 | 0.4703 | +1.81% | 8/12 |
| json | 64 | 64 | Shanraq Hyper | 211,455.7 | 157,773–215,445 | 0.4073 | +3.48% | 12/12 |
| payment | 64 | 0 | XXX Native | 2,714.2 | 2,153–3,337 | 27.9990 | — | — |
| payment | 64 | 0 | XXXI Native | 2,713.2 | 2,113–3,433 | 29.5727 | -0.04% | 7/12 |
| payment | 64 | 0 | Shanraq Hyper | 2,750.7 | 2,465–3,603 | 27.9981 | +1.34% | 6/12 |
| payment | 64 | 64 | XXX Native | 2,813.5 | 2,487–3,773 | 28.9796 | — | — |
| payment | 64 | 64 | XXXI Native | 2,716.8 | 2,564–3,361 | 27.0337 | -3.44% | 6/12 |
| payment | 64 | 64 | Shanraq Hyper | 2,817.3 | 2,535–3,719 | 27.0775 | +0.13% | 7/12 |

288 validated runs · 903,168 timed requests · 0 errors.
