# XXXVII · Adaptive group commit

macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.97.0 (2d8144b78 2026-07-07) · 2026-12-18T15:39:54.930413+00:00 · Now drawing from 'Battery Power', lowpowermode=0

Each row includes all four rounds. Ranges show the minimum and maximum.
Compare the same transport and client count. Changes use unrounded medians
relative to the XXXVI control. Lower p99 is better. Reopen covers process
launch through recovered readiness. Peak RSS covers the original server.

## Cold · 64 clients · 0 warmup · 8,192 timed

| Build | Payments/s | Change | p50 ms | p99 ms | Change | Reopen ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| XXXVI Native | 8,125 (7,420–8,284) | — | 8.03 | 12.17 (9.94–19.29) | — | 95 | 20.9 |
| XXXVII Native | 8,351 (8,125–8,715) | +2.8% | 7.68 | 11.22 (10.96–11.60) | -7.8% | 96 | 21.2 |
| XXXVI Hyper | 8,415 (8,076–8,742) | — | 7.79 | 11.55 (11.38–12.10) | — | 98 | 23.0 |
| XXXVII Hyper | 8,215 (8,097–8,285) | -2.4% | 8.03 | 11.73 (10.93–13.57) | +1.5% | 95 | 21.7 |

## Warm · 64 clients · 1,024 warmup · 64,512 timed

| Build | Payments/s | Change | p50 ms | p99 ms | Change | Reopen ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| XXXVI Native | 7,285 (7,017–7,339) | — | 8.93 | 15.39 (14.23–18.01) | — | 676 | 109.3 |
| XXXVII Native | 7,466 (7,411–7,893) | +2.5% | 8.87 | 12.10 (12.03–12.14) | -21.3% | 677 | 109.3 |
| XXXVI Hyper | 7,197 (6,455–7,550) | — | 8.90 | 16.54 (12.03–19.93) | — | 681 | 110.0 |
| XXXVII Hyper | 7,396 (7,272–7,647) | +2.8% | 8.91 | 12.02 (11.95–12.18) | -27.3% | 677 | 110.1 |

| Build | First quarter /s | Last quarter /s | Rounds ≥10k | Seconds ≥10k | Seconds ≥15k | Worst – best second | Rolling minimum |
|---|---:|---:|---:|---:|---:|---:|---:|
| XXXVI Native | 7,551 | 7,251 | 0/4 | 0/33 | 0/33 | 4,320–8,060 | 4,288 |
| XXXVII Native | 7,813 | 7,384 | 0/4 | 0/32 | 0/32 | 7,168–9,088 | 6,976 |
| XXXVI Hyper | 7,299 | 7,283 | 0/4 | 0/34 | 0/34 | 4,320–8,355 | 3,808 |
| XXXVII Hyper | 7,553 | 7,347 | 0/4 | 0/32 | 0/32 | 6,848–8,703 | 6,720 |

## Cold · 128 clients · 0 warmup · 8,192 timed

| Build | Payments/s | Change | p50 ms | p99 ms | Change | Reopen ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| XXXVI Native | 14,620 (13,151–15,164) | — | 7.97 | 17.67 (17.50–18.83) | — | 93 | 22.2 |
| XXXVII Native | 15,884 (14,388–17,143) | +8.6% | 7.74 | 18.65 (16.51–19.91) | +5.5% | 92 | 22.3 |
| XXXVI Hyper | 13,979 (13,058–16,823) | — | 8.05 | 18.27 (16.83–20.71) | — | 93 | 24.5 |
| XXXVII Hyper | 16,952 (15,337–17,386) | +21.3% | 7.31 | 16.60 (14.60–17.46) | -9.1% | 91 | 24.5 |

## Warm · 128 clients · 1,024 warmup · 64,512 timed

| Build | Payments/s | Change | p50 ms | p99 ms | Change | Reopen ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| XXXVI Native | 9,921 (9,709–9,939) | — | 10.77 | 21.27 (20.98–21.69) | — | 682 | 110.2 |
| XXXVII Native | 11,449 (11,360–11,962) | +15.4% | 9.97 | 21.57 (20.92–22.76) | +1.4% | 681 | 109.3 |
| XXXVI Hyper | 9,939 (9,855–9,944) | — | 11.67 | 22.09 (21.04–22.17) | — | 678 | 112.2 |
| XXXVII Hyper | 11,717 (11,481–11,984) | +17.9% | 9.87 | 20.54 (19.76–21.69) | -7.0% | 678 | 112.9 |

| Build | First quarter /s | Last quarter /s | Rounds ≥10k | Seconds ≥10k | Seconds ≥15k | Worst – best second | Rolling minimum |
|---|---:|---:|---:|---:|---:|---:|---:|
| XXXVI Native | 10,920 | 9,464 | 0/4 | 6/24 | 0/24 | 8,989–11,505 | 8,837 |
| XXXVII Native | 12,844 | 11,118 | 4/4 | 20/20 | 0/20 | 10,591–14,230 | 10,301 |
| XXXVI Hyper | 11,190 | 9,472 | 0/4 | 6/24 | 0/24 | 9,030–12,400 | 8,804 |
| XXXVII Hyper | 12,545 | 11,573 | 4/4 | 20/20 | 0/20 | 10,605–12,912 | 10,399 |

### Individual warm runs at 128 clients

| Build | Round | Payments/s | p99 ms | Seconds below 10k | Completions by full second |
|---|---:|---:|---:|---:|---|
| XXXVI Native | 1 | 9,928 | 20.98 | 5/6 | 11,353 · 9,678 · 9,885 · 9,657 · 9,933 · 9,452 |
| XXXVI Native | 2 | 9,939 | 21.17 | 4/6 | 11,371 · 10,461 · 9,680 · 9,500 · 9,261 · 9,445 |
| XXXVI Native | 3 | 9,709 | 21.69 | 4/6 | 11,505 · 10,122 · 8,989 · 9,282 · 9,184 · 9,048 |
| XXXVI Native | 4 | 9,914 | 21.36 | 5/6 | 11,355 · 9,864 · 9,448 · 9,804 · 9,742 · 9,442 |
| XXXVII Native | 1 | 11,360 | 20.92 | 0/5 | 12,777 · 11,632 · 10,728 · 10,964 · 10,835 |
| XXXVII Native | 2 | 11,962 | 22.76 | 0/5 | 13,692 · 11,659 · 11,637 · 11,167 · 12,203 |
| XXXVII Native | 3 | 11,477 | 21.71 | 0/5 | 14,230 · 11,406 · 10,691 · 10,652 · 10,591 |
| XXXVII Native | 4 | 11,421 | 21.42 | 0/5 | 12,234 · 11,591 · 11,128 · 11,070 · 10,945 |
| XXXVI Hyper | 1 | 9,944 | 22.04 | 4/6 | 11,750 · 10,368 · 9,769 · 9,308 · 9,269 · 9,378 |
| XXXVI Hyper | 2 | 9,938 | 22.17 | 5/6 | 12,400 · 9,789 · 9,030 · 9,747 · 9,450 · 9,487 |
| XXXVI Hyper | 3 | 9,855 | 22.15 | 5/6 | 11,336 · 9,332 · 9,869 · 9,470 · 9,872 · 9,265 |
| XXXVI Hyper | 4 | 9,940 | 21.04 | 4/6 | 11,579 · 10,096 · 9,840 · 9,373 · 9,327 · 9,419 |
| XXXVII Hyper | 1 | 11,610 | 19.84 | 0/5 | 12,485 · 11,801 · 11,116 · 11,321 · 11,242 |
| XXXVII Hyper | 2 | 11,984 | 19.76 | 0/5 | 12,861 · 11,726 · 11,543 · 11,684 · 12,317 |
| XXXVII Hyper | 3 | 11,481 | 21.24 | 0/5 | 12,192 · 12,237 · 10,721 · 10,605 · 11,868 |
| XXXVII Hyper | 4 | 11,824 | 21.69 | 0/5 | 12,912 · 12,287 · 11,740 · 10,829 · 11,602 |

64 runs · 2,326,528 timed payments · 2,359,296 receipts checked after restart · 129 power samples.

Latency uses per-round nearest ranks. Quarters split elapsed time. Full seconds count completions in (start, end] from the timing barrier. Rolling minimum checks every possible full second inside each run, including windows ending in the final fraction. See [method and limitations](README.md).
