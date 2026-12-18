# XXXVI · Payment throughput and journal recovery

macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.97.0 (2d8144b78 2026-07-07) · 2026-12-18T15:17:51.897911+00:00 · Now drawing from 'Battery Power', lowpowermode=0

All four rounds count. Parentheses show the full range around the median.
Latency columns use the median of per-round nearest ranks. Reopen measures
process launch through readiness after a forced stop. Peak RSS covers the
original server process. The client and recovery checks run separately.
Compare builds at 64 clients only. The 128-client case changes concurrency.

## Cold · 64 clients · 0 warmup · 8,192 timed

| Build | Payments/s | p50 ms | p95 ms | p99 ms | Reopen ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|
| XXXV Native | 8,343 (7,645–8,674) | 7.80 | 9.69 | 11.91 (11.21–12.55) | 127 (123–133) | 20.5 |
| XXXVI Native | 8,446 (8,361–9,171) | 7.70 | 9.86 | 11.12 (9.49–11.55) | 96 (91–96) | 20.6 |
| XXXV Hyper | 8,694 (7,761–8,721) | 7.41 | 9.75 | 11.85 (10.87–12.26) | 125 (123–128) | 21.7 |
| XXXVI Hyper | 8,622 (7,998–9,244) | 7.50 | 9.80 | 11.43 (10.21–11.98) | 95 (93–95) | 21.9 |

## Warm · 64 clients · 1,024 warmup · 64,512 timed

| Build | Payments/s | p50 ms | p95 ms | p99 ms | Reopen ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|
| XXXV Native | 7,279 (7,066–7,353) | 8.92 | 10.83 | 16.24 (10.98–17.37) | 927 (927–933) | 109.4 |
| XXXVI Native | 7,414 (7,109–7,541) | 8.85 | 10.60 | 14.16 (11.82–17.37) | 676 (668–678) | 109.5 |
| XXXV Hyper | 7,337 (7,232–7,491) | 8.93 | 10.29 | 13.30 (12.21–14.31) | 939 (929–980) | 110.3 |
| XXXVI Hyper | 7,357 (5,552–7,423) | 8.93 | 10.22 | 13.15 (12.12–20.94) | 681 (678–688) | 109.7 |

| Build | First quarter /s | Last quarter /s | Full seconds ≥10k | ≥15k | Best second /s |
|---|---:|---:|---:|---:|---:|
| XXXV Native | 7,686 | 7,206 | 0/33 | 0/33 | 8,228 |
| XXXVI Native | 7,465 | 7,335 | 0/33 | 0/33 | 8,448 |
| XXXV Hyper | 7,583 | 7,284 | 0/32 | 0/32 | 8,283 |
| XXXVI Hyper | 7,671 | 7,246 | 0/35 | 0/35 | 8,247 |

## Warm · 128 clients · 1,024 warmup · 64,512 timed

| Build | Payments/s | p50 ms | p95 ms | p99 ms | Reopen ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|
| XXXVI Native | 9,963 (9,734–10,149) | 10.78 | 18.87 | 21.79 (20.76–24.08) | 680 (674–681) | 109.1 |
| XXXVI Hyper | 9,918 (9,798–10,001) | 11.26 | 18.57 | 20.98 (20.42–22.39) | 676 (674–702) | 112.7 |

| Build | First quarter /s | Last quarter /s | Full seconds ≥10k | ≥15k | Best second /s |
|---|---:|---:|---:|---:|---:|
| XXXVI Native | 10,783 | 9,780 | 6/24 | 0/24 | 12,026 |
| XXXVI Hyper | 11,137 | 9,430 | 4/24 | 0/24 | 12,312 |

40 runs · 1,679,360 timed payments · 1,703,936 receipts checked after restart · 81 power observations.

Quarters use elapsed time. Each full second counts completions in (start, end]. Only the full-second columns omit the trailing fraction. These are short, closed-loop tests on one host. See the [protocol](README.md).
