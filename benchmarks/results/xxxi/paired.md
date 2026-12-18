# Native response delivery · paired local comparison

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T13:32:09.982622+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Baseline 7e2839b 0b3faca46c5f113ef72f0438d7c2f44b3144d2022416597f3233d67ee7d87cb5

Candidate 5237b203c2470359aa44c6fc1b0909f399e8e8fe6daf4d724c5168da03ffdf87

One HTTP worker per server. HTTP/1.1 loopback keep-alive, one outstanding request per client. No TLS. Cold starts with untouched sockets, warm uses 64 untimed requests. Each of six adapter orders runs twice. Rates are medians across 12 rounds. Latency is the median of round p99s. Payment uses one shared implementation with three local journals. All results are specific to this host and these payloads.

| Workload | Clients | Warmup | Transport | Median req/s | Min–max | p99 ms | vs XXX | Faster than XXX |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| json | 1 | 0 | XXX Native | 48,669.3 | 30,676–53,471 | 0.0301 | — | — |
| json | 1 | 0 | XXXI Native | 48,718.2 | 47,525–55,368 | 0.0298 | +0.10% | 6/12 |
| json | 1 | 0 | Shanraq Hyper | 48,244.0 | 46,419–59,765 | 0.0305 | -0.87% | 3/12 |
| json | 1 | 64 | XXX Native | 48,606.3 | 25,882–50,125 | 0.0297 | — | — |
| json | 1 | 64 | XXXI Native | 48,821.2 | 42,519–58,516 | 0.0311 | +0.44% | 8/12 |
| json | 1 | 64 | Shanraq Hyper | 48,591.7 | 47,854–58,717 | 0.0292 | -0.03% | 5/12 |
| json | 16 | 0 | XXX Native | 193,898.3 | 92,183–196,621 | 0.1258 | — | — |
| json | 16 | 0 | XXXI Native | 200,365.2 | 144,425–203,932 | 0.1289 | +3.34% | 11/12 |
| json | 16 | 0 | Shanraq Hyper | 202,022.3 | 154,887–205,309 | 0.1214 | +4.19% | 11/12 |
| json | 16 | 64 | XXX Native | 199,793.3 | 195,824–203,779 | 0.1170 | — | — |
| json | 16 | 64 | XXXI Native | 206,810.5 | 198,788–210,240 | 0.1187 | +3.51% | 12/12 |
| json | 16 | 64 | Shanraq Hyper | 209,679.2 | 205,981–213,554 | 0.1139 | +4.95% | 12/12 |
| json | 64 | 0 | XXX Native | 193,092.0 | 181,847–198,105 | 1.4220 | — | — |
| json | 64 | 0 | XXXI Native | 193,273.5 | 170,415–198,169 | 1.3996 | +0.09% | 7/12 |
| json | 64 | 0 | Shanraq Hyper | 195,116.3 | 181,564–201,843 | 1.5000 | +1.05% | 9/12 |
| json | 64 | 64 | XXX Native | 204,180.6 | 155,016–207,939 | 0.4607 | — | — |
| json | 64 | 64 | XXXI Native | 207,492.6 | 172,051–212,666 | 0.4796 | +1.62% | 8/12 |
| json | 64 | 64 | Shanraq Hyper | 211,271.7 | 148,665–216,628 | 0.4247 | +3.47% | 10/12 |
| payment | 64 | 0 | XXX Native | 3,078.3 | 2,487–3,478 | 26.3778 | — | — |
| payment | 64 | 0 | XXXI Native | 3,020.3 | 2,354–3,423 | 27.0995 | -1.89% | 7/12 |
| payment | 64 | 0 | Shanraq Hyper | 2,825.7 | 2,478–3,386 | 28.1450 | -8.21% | 3/12 |
| payment | 64 | 64 | XXX Native | 2,989.9 | 2,469–3,435 | 24.9651 | — | — |
| payment | 64 | 64 | XXXI Native | 2,902.9 | 2,665–3,483 | 26.1852 | -2.91% | 7/12 |
| payment | 64 | 64 | Shanraq Hyper | 3,008.0 | 2,027–3,277 | 28.0322 | +0.61% | 7/12 |

288 validated runs · 903,168 timed requests · 0 errors.
