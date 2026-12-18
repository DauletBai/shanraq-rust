# XXXVIII · High-throughput journal and tail latency

macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.97.0 (2d8144b78 2026-07-07) · 2026-12-18T15:56:48.108292+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Four rounds per row. Median (minimum–maximum). Compare each transport to its own XXXVII control. Lower p99 is better. RSS is the server process peak. [Method](README.md).

## Cold · 64 clients · 0 warmup · 8,192 timed

| Build | Payments/s | Change | p99 ms | Change | Reopen ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| XXXVII Native | 8,857 (7,506–9,242) | — | 12.80 (11.50–17.99) | — | 96 | 21.5 |
| XXXVIII Native | 8,716 (8,088–8,953) | -1.6% | 11.66 (11.26–12.41) | -8.9% | 96 | 22.3 |
| XXXVII Hyper | 8,598 (7,710–9,345) | — | 14.22 (10.19–18.20) | — | 95 | 21.2 |
| XXXVIII Hyper | 9,378 (7,967–9,585) | +9.1% | 10.94 (9.93–11.52) | -23.1% | 95 | 23.1 |

## Warm · 64 clients · 1,024 warmup · 64,512 timed

| Build | Payments/s | Change | p99 ms | Change | Reopen ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| XXXVII Native | 7,829 (7,744–7,976) | — | 12.69 (12.00–13.24) | — | 692 | 109.5 |
| XXXVIII Native | 7,871 (7,587–8,284) | +0.5% | 12.48 (12.03–12.95) | -1.6% | 685 | 111.4 |
| XXXVII Hyper | 7,829 (7,582–8,056) | — | 13.69 (12.91–16.66) | — | 696 | 110.6 |
| XXXVIII Hyper | 7,735 (7,375–8,077) | -1.2% | 12.71 (11.81–14.37) | -7.1% | 699 | 111.1 |

| Build | Full seconds ≥15k | Worst–best second | Rolling minimum |
|---|---:|---:|---:|
| XXXVII Native | 0/32 | 6,912–9,141 | 6,786 |
| XXXVIII Native | 0/31 | 7,104–9,287 | 6,976 |
| XXXVII Hyper | 0/32 | 6,849–8,576 | 6,721 |
| XXXVIII Hyper | 0/31 | 7,011–8,320 | 6,743 |

## Cold · 128 clients · 0 warmup · 8,192 timed

| Build | Payments/s | Change | p99 ms | Change | Reopen ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| XXXVII Native | 15,943 (14,694–17,212) | — | 17.34 (15.72–24.07) | — | 92 | 22.0 |
| XXXVIII Native | 16,815 (15,585–18,718) | +5.5% | 13.09 (10.73–14.21) | -24.5% | 92 | 23.8 |
| XXXVII Hyper | 16,834 (15,206–17,687) | — | 17.43 (14.57–20.19) | — | 92 | 24.1 |
| XXXVIII Hyper | 16,040 (14,857–17,675) | -4.7% | 14.57 (12.06–22.01) | -16.4% | 93 | 25.0 |

## Warm · 128 clients · 1,024 warmup · 64,512 timed

| Build | Payments/s | Change | p99 ms | Change | Reopen ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| XXXVII Native | 11,446 (11,317–12,825) | — | 21.02 (20.59–23.40) | — | 691 | 111.2 |
| XXXVIII Native | 13,132 (12,996–13,355) | +14.7% | 15.22 (13.57–16.50) | -27.6% | 688 | 111.1 |
| XXXVII Hyper | 12,122 (11,974–12,468) | — | 20.98 (19.19–21.11) | — | 692 | 112.7 |
| XXXVIII Hyper | 13,237 (12,746–13,554) | +9.2% | 17.12 (13.53–22.70) | -18.4% | 688 | 112.4 |

| Build | Full seconds ≥15k | Worst–best second | Rolling minimum |
|---|---:|---:|---:|
| XXXVII Native | 0/20 | 10,455–13,803 | 10,232 |
| XXXVIII Native | 0/16 | 12,544–14,462 | 12,032 |
| XXXVII Hyper | 0/20 | 10,854–14,485 | 10,535 |
| XXXVIII Hyper | 0/17 | 12,356–14,328 | 11,871 |

64 runs · 2,326,528 timed payments · 2,359,296 receipts verified after restart.

## Separate Hyper rotation · 128 clients · XXXVIII only

1,507,328 payments across 23 books. Client time 123.76 s (12,179/s). Wall time including rotations 129.71 s (11,620/s). Book p99 in ms 15.51 (14.07–19.62). 0/115 full seconds reached 15,000/s. 4/23 books had p99 below 15 ms. Each book starts fresh. Recovery checks follow the entire rotation.
