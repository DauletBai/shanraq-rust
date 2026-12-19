# XLI · Journal and commit measurements

## Burst startup only

macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.97.0 (2d8144b78 2026-07-07) · Now drawing from 'AC Power', lowpowermode=0

Medians across four paired runs. The range covers all rates. Max is the median of individual maxima. [Method](README.md).

### Native · 128 clients · 1,024 warmup · 64,512 timed

| Build | req/s | Min–max | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| before | 12,781 | 12,543–12,885 | 9.994 | 12.364 | 14.603 | 15.625 | 24.081 | 110.82 |
| after | 12,641 | 12,322–12,716 | 10.032 | 12.533 | 14.500 | 16.941 | 26.963 | 108.73 |

Rate -1.10%. Candidate wins 2/4 pairs.

p99 -0.71%. Candidate wins 3/4 pairs.

## Earlier trial with a combined frame and hash write

macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.97.0 (2d8144b78 2026-07-07) · Now drawing from 'AC Power', lowpowermode=0

Medians across four paired runs. The range covers all rates. Max is the median of individual maxima. [Method](README.md).

### Native · 128 clients · 1,024 warmup · 64,512 timed

| Build | req/s | Min–max | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| before | 13,626 | 12,892–13,908 | 9.069 | 12.241 | 14.928 | 15.982 | 29.601 | 114.83 |
| after | 13,784 | 13,541–13,907 | 9.028 | 12.053 | 14.125 | 17.191 | 32.345 | 109.05 |

Rate +1.16%. Candidate wins 2/4 pairs.

p99 -5.38%. Candidate wins 2/4 pairs.

## Separate Native diagnostics for the combined trial · milliseconds

Six cold runs of 1,024 payments per build. Pooled nearest ranks by stage. Preparation, write and sync are per voter in multi-command groups. Drain is the remaining wait for workers after the inline voter. Intervals overlap. Do not add these percentiles.

| Build | Stage | Samples | p50 | p99 |
|---|---|---:|---:|---:|
| original | Prepare | 144 | 0.283 | 0.569 |
| original | Write | 144 | 0.137 | 0.394 |
| original | Sync | 144 | 3.983 | 12.133 |
| original | Worker drain | 48 | 1.868 | 9.453 |
| original | Local batch | 48 | 5.702 | 12.626 |
| original | Submit | 54 | 6.429 | 13.633 |
| original | Queue | 6144 | 0.698 | 7.963 |
| final | Prepare | 150 | 0.239 | 0.468 |
| final | Write | 150 | 0.082 | 0.759 |
| final | Sync | 150 | 4.063 | 7.488 |
| final | Worker drain | 50 | 1.610 | 6.002 |
| final | Local batch | 50 | 5.037 | 9.824 |
| final | Submit | 50 | 5.939 | 11.050 |
| final | Queue | 6144 | 0.647 | 5.896 |

Submissions per run. original · 9, 9, 9, 9, 9, 9. final · 10, 8, 8, 8, 8, 8.

