# XLII · Adaptive scheduling

## Long books · 128-session policy

macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.97.0 (2d8144b78 2026-07-07) · Now drawing from 'AC Power', lowpowermode=0

Medians across four paired runs. The range covers all rates. Max is the median of individual maxima. [Method](README.md).

### Native · 128 clients · 1,024 warmup · 64,512 timed

| Build | req/s | Min–max | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| before | 12,405 | 12,158–12,675 | 10.043 | 13.519 | 14.163 | 15.022 | 22.637 | 108.51 |
| after | 12,595 | 12,518–12,671 | 10.035 | 12.753 | 14.077 | 15.849 | 23.815 | 109.59 |

Rate +1.53%. Candidate wins 2/4 pairs.

p99 -0.61%. Candidate wins 3/4 pairs.

## Long books · earlier trial

macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.97.0 (2d8144b78 2026-07-07) · Now drawing from 'AC Power', lowpowermode=0

Medians across four paired runs. The range covers all rates. Max is the median of individual maxima. [Method](README.md).

### Native · 128 clients · 1,024 warmup · 64,512 timed

| Build | req/s | Min–max | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| before | 12,657 | 12,013–12,872 | 10.021 | 13.077 | 15.441 | 17.344 | 29.933 | 109.04 |
| after | 12,548 | 12,453–13,004 | 10.008 | 12.961 | 14.692 | 17.298 | 23.175 | 109.80 |

Rate -0.87%. Candidate wins 3/4 pairs.

p99 -4.85%. Candidate wins 3/4 pairs.

### 64-client control · 64 warmup and 896 measured per run

A uses the default policy. B and C use the identical XLI executable. Each order occurs once per transport.

| Transport | Slot | Median req/s | Min–max | Median p99 ms |
|---|---|---:|---:|---:|
| Native | A | 7,904 | 6,414–8,576 | 14.248 |
| Native | B | 8,710 | 3,850–10,837 | 14.565 |
| Native | C | 9,056 | 6,672–9,924 | 9.475 |
| Shanraq Hyper | A | 8,702 | 5,746–9,266 | 9.610 |
| Shanraq Hyper | B | 8,521 | 6,547–10,206 | 10.550 |
| Shanraq Hyper | C | 8,714 | 6,980–10,336 | 10.022 |

## 64 sessions only · 24 pairs per transport

Same binaries, without other cases in between. The four combinations of transport order and build order each occur six times.

### Native · 64 clients · 64 warmup · 896 timed

| Build | req/s | Min–max | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| before | 6,643 | 6,049–7,580 | 8.976 | 12.600 | 16.222 | 22.136 | 18.368 | 7.01 |
| after | 6,523 | 6,066–7,568 | 9.114 | 11.212 | 16.908 | 18.900 | 17.634 | 7.06 |

Rate -1.79%. Candidate wins 11/24 pairs.

p99 +4.22%. Candidate wins 13/24 pairs.

| First build | XLI median req/s | XLII median req/s |
|---|---:|---:|
| XLI | 6,838 | 6,524 |
| XLII | 6,460 | 6,482 |

### Shanraq Hyper · 64 clients · 64 warmup · 896 timed

| Build | req/s | Min–max | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| before | 6,538 | 5,845–8,734 | 9.137 | 11.682 | 15.693 | 20.720 | 18.039 | 8.05 |
| after | 6,460 | 5,665–7,620 | 9.029 | 12.231 | 16.127 | 30.090 | 17.668 | 8.23 |

Rate -1.20%. Candidate wins 14/24 pairs.

p99 +2.77%. Candidate wins 12/24 pairs.

| First build | XLI median req/s | XLII median req/s |
|---|---:|---:|
| XLI | 6,449 | 6,430 |
| XLII | 6,674 | 6,504 |

