# XL · 128 persistent HTTP/1.1 connections

[Method and limitations](README.md) · Now drawing from 'Battery Power', lowpowermode=0 · rustc 1.99.0 (b940084d7 2026-09-28)

Each column gives the median of per-run values except the rate range and worst p99. Max is the median of run maxima. Bold marks the best current median per metric in bursts. The unmerged XL candidate is listed separately. Changes compare medians. Counts compare individual rounds.

## JSON · cold · 4,096 timed · 14 rounds

| Adapter | req/s | Rate range | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB | Start ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Hyper | **187,841** | 180,673–192,500 | 0.578 | 0.818 | **2.428** | 3.330 | **3.127** | 11.023 | 4.664 |
| Shanraq Hyper | 187,141 | 101,261–195,611 | 0.579 | **0.813** | 2.503 | 8.620 | 3.380 | 11.031 | 4.779 |
| Shanraq Native (XXXIX) | 186,821 | 50,544–193,252 | **0.578** | 0.832 | 2.598 | 24.812 | 3.489 | **10.594** | 4.700 |
| Axum | 170,854 | 100,008–177,213 | 0.681 | 0.951 | 2.499 | 7.994 | 3.445 | 11.125 | 4.844 |
| Actix Web | 141,217 | 93,611–146,311 | 0.844 | 1.096 | 2.721 | 7.991 | 3.206 | 11.406 | **4.658** |
| Laravel Rust | 90,475 | 72,464–92,178 | 1.317 | 1.516 | 3.100 | 16.019 | 4.244 | 15.688 | 5.234 |
| Native XL (candidate) | 188,834 | 182,540–197,777 | 0.582 | 0.856 | 2.567 | 2.973 | 3.341 | 10.594 | 4.817 |

| Native XL vs | Rate change | Higher rate | p99 change | Lower p99 |
|---|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | +1.08% | 7/14 | -1.20% | 8/14 |
| Shanraq Hyper | +0.90% | 6/14 | +2.58% | 7/14 |
| Hyper | +0.53% | 9/14 | +5.73% | 9/14 |
| Axum | +10.52% | 14/14 | +2.74% | 7/14 |
| Actix Web | +33.72% | 14/14 | -5.65% | 10/14 |
| Laravel Rust | +108.71% | 14/14 | -17.18% | 11/14 |

## JSON · warm · 4,096 timed · 14 rounds

| Adapter | req/s | Rate range | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB | Start ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | **213,805** | 185,482–220,106 | **0.577** | **0.687** | **0.868** | 1.202 | **0.990** | **10.609** | 4.692 |
| Hyper | 210,840 | 79,596–214,447 | 0.581 | 0.702 | 0.884 | 23.223 | 1.033 | 11.016 | 4.765 |
| Shanraq Hyper | 209,524 | 98,870–217,767 | 0.580 | 0.736 | 0.904 | 10.065 | 1.014 | 11.031 | 4.753 |
| Axum | 190,980 | 183,560–196,210 | 0.684 | 0.823 | 0.951 | 1.204 | 1.042 | 11.156 | **4.642** |
| Actix Web | 154,239 | 151,288–156,575 | 0.847 | 0.989 | 1.099 | 1.300 | 1.175 | 11.422 | 4.674 |
| Laravel Rust | 96,138 | 86,582–97,232 | 1.318 | 1.431 | 1.520 | 3.759 | 1.557 | 15.703 | 5.273 |
| Native XL (candidate) | 211,349 | 178,611–216,508 | 0.580 | 0.663 | 0.894 | 1.143 | 0.995 | 10.609 | 4.595 |

| Native XL vs | Rate change | Higher rate | p99 change | Lower p99 |
|---|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | -1.15% | 4/14 | +3.02% | 6/14 |
| Shanraq Hyper | +0.87% | 10/14 | -1.07% | 7/14 |
| Hyper | +0.24% | 8/14 | +1.19% | 7/14 |
| Axum | +10.67% | 13/14 | -6.02% | 9/14 |
| Actix Web | +37.03% | 14/14 | -18.62% | 13/14 |
| Laravel Rust | +119.84% | 14/14 | -41.18% | 14/14 |

## Payments · cold · 896 timed · 14 rounds

| Adapter | req/s | Rate range | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB | Start ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Hyper | **14,761** | 12,207–17,850 | **7.054** | 13.889 | 14.120 | 20.416 | 14.450 | 15.969 | 22.846 |
| Hyper | 14,577 | 10,101–18,283 | 7.534 | **13.598** | **13.883** | 21.154 | 14.322 | 16.047 | 23.325 |
| Axum | 14,277 | 11,703–18,495 | 7.434 | 13.729 | 14.064 | 18.737 | **14.191** | 16.344 | **22.810** |
| Shanraq Native (XXXIX) | 14,129 | 12,974–17,724 | 7.846 | 14.339 | 14.526 | 20.844 | 14.620 | **14.562** | 22.822 |
| Actix Web | 14,032 | 11,526–17,773 | 7.988 | 14.259 | 14.406 | 19.047 | 14.438 | 17.266 | 23.006 |
| Laravel Rust | 13,151 | 11,764–16,423 | 8.037 | 15.722 | 16.126 | 19.888 | 17.050 | 21.438 | 24.340 |
| Native XL (candidate) | 14,422 | 11,415–19,556 | 7.032 | 14.952 | 15.299 | 22.145 | 15.572 | 14.531 | 23.049 |

| Native XL vs | Rate change | Higher rate | p99 change | Lower p99 |
|---|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | +2.07% | 6/14 | +5.32% | 7/14 |
| Shanraq Hyper | -2.30% | 6/14 | +8.35% | 7/14 |
| Hyper | -1.06% | 8/14 | +10.20% | 8/14 |
| Axum | +1.02% | 6/14 | +8.79% | 6/14 |
| Actix Web | +2.78% | 10/14 | +6.20% | 7/14 |
| Laravel Rust | +9.67% | 10/14 | -5.12% | 7/14 |

## Payments · warm · 896 timed · 14 rounds

| Adapter | req/s | Rate range | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB | Start ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | **14,549** | 11,602–17,307 | **7.081** | 10.008 | **10.190** | 20.291 | 15.488 | **14.680** | **22.900** |
| Axum | 14,208 | 10,891–17,294 | 7.781 | 9.977 | 10.833 | 14.492 | **14.941** | 16.289 | 24.970 |
| Hyper | 13,932 | 10,565–17,158 | 7.489 | **9.825** | 10.966 | 15.622 | 14.945 | 15.984 | 24.323 |
| Shanraq Hyper | 13,560 | 11,598–17,353 | 7.519 | 10.569 | 11.155 | 17.460 | 16.237 | 16.078 | 23.215 |
| Actix Web | 13,500 | 11,572–18,411 | 8.004 | 11.036 | 11.392 | 15.511 | 15.073 | 17.383 | 23.130 |
| Laravel Rust | 13,439 | 10,572–16,230 | 8.081 | 11.408 | 12.255 | 21.375 | 17.207 | 21.500 | 23.288 |
| Native XL (candidate) | 14,159 | 10,425–18,230 | 7.543 | 10.131 | 10.678 | 19.002 | 16.350 | 14.633 | 24.440 |

| Native XL vs | Rate change | Higher rate | p99 change | Lower p99 |
|---|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | -2.68% | 6/14 | +4.79% | 6/14 |
| Shanraq Hyper | +4.42% | 9/14 | -4.27% | 8/14 |
| Hyper | +1.63% | 7/14 | -2.63% | 8/14 |
| Axum | -0.34% | 7/14 | -1.44% | 8/14 |
| Actix Web | +4.88% | 8/14 | -6.27% | 8/14 |
| Laravel Rust | +5.36% | 8/14 | -12.87% | 11/14 |

## Payments · warm · 64,512 timed · 4 rounds

| Adapter | req/s | Rate range | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB | Reopen ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | 12,391 | 12,237–12,439 | 10.060 | 13.009 | 14.680 | 16.516 | 26.155 | 109.992 | 672.796 |
| Native XL (candidate) | 12,068 | 11,932–12,327 | 10.233 | 13.500 | 15.008 | 17.294 | 35.023 | 112.227 | 671.991 |

| Native XL vs | Rate change | Higher rate | p99 change | Lower p99 |
|---|---:|---:|---:|---:|
| Shanraq Native (XXXIX) | -2.60% | 1/4 | +2.23% | 2/4 |

## Direct Hyper · earlier and current observations

Same pinned version. XXXIX used 12 runs and XL used 14 with an extra control and pauses. The difference shows run-to-run variation across sessions, not a Hyper upgrade.

| Workload | XXXIX req/s | XL req/s | Rate change | XXXIX p99 ms | XL p99 ms |
|---|---:|---:|---:|---:|---:|
| json · cold | 183,738 | 187,841 | +2.23% | 2.986 | 2.428 |
| json · warm | 210,567 | 210,840 | +0.13% | 0.897 | 0.884 |
| payment · cold | 15,850 | 14,577 | -8.03% | 13.600 | 13.883 |
| payment · warm | 17,178 | 13,932 | -18.90% | 7.745 | 10.966 |

## Long books · completions in the slowest full second

Windows (start, start + 1 s] start at zero and at every completion with a full second left.

| Round | Build | req/s | Slowest second | p99 ms | Max ms |
|---:|---|---:|---:|---:|---:|
| 1 | Shanraq Native (XXXIX) | 12,387 | 11,776 | 14.745 | 25.875 |
| 1 | Native XL (candidate) | 11,932 | 11,398 | 17.294 | 44.103 |
| 2 | Native XL (candidate) | 11,995 | 11,392 | 15.036 | 24.219 |
| 2 | Shanraq Native (XXXIX) | 12,439 | 11,704 | 16.516 | 41.627 |
| 3 | Shanraq Native (XXXIX) | 12,237 | 11,776 | 14.616 | 26.436 |
| 3 | Native XL (candidate) | 12,327 | 11,705 | 14.239 | 27.190 |
| 4 | Native XL (candidate) | 12,142 | 11,468 | 14.981 | 42.856 |
| 4 | Shanraq Native (XXXIX) | 12,394 | 11,904 | 14.380 | 25.095 |

## Instrumented Native · 1,024 cold payments per run · 6 pairs

Median of run percentiles. Group submission includes local voter work. The queue includes both backlog and collection. Percentiles cannot be added.

| Version | Median groups | Stage | p50 ms | p99 ms |
|---|---:|---|---:|---:|
| XXXIX | 9 | queue | 1.2002 | 5.1232 |
| XXXIX | 9 | submit | 6.9095 | 9.6032 |
| XXXIX | 9 | local batch | 6.4212 | 8.8637 |
| XXXIX | 9 | native delivery | 0.0023 | 0.0057 |
| XXXIX | 9 | client | 10.9703 | 18.2346 |
| XL | 9 | queue | 1.1351 | 5.1335 |
| XL | 9 | submit | 7.0434 | 8.8486 |
| XL | 9 | local batch | 6.3918 | 7.9836 |
| XL | 9 | native delivery | 0.0024 | 0.0058 |
| XL | 9 | client | 11.0742 | 18.0707 |

## Isolated head framing · median nanoseconds over 12 passes

| Bytes | Native XXXIX | Native XL | Time change |
|---:|---:|---:|---:|
| 63 | 47.81 | 28.29 | -40.83% |
| 191 | 164.23 | 89.94 | -45.24% |
| 1087 | 813.29 | 481.85 | -40.75% |
| 7963 | 5780.38 | 3467.78 | -40.01% |

