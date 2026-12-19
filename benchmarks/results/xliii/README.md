# XLIII · Benchmark reliability and reproducibility

[Interactive archive and summary](https://shanraq.com/rust/benchmarks#cross) · [Method and paired runner](../../cross/README.md)

19 December 2026 · Apple M2 · Rust 1.99.0 · Battery power · Low Power Mode off

These tables cover two of 20 scenarios. They use 128 warm HTTP/1.1 connections on loopback with one HTTP worker per server. Each adapter occupied every position once per six-round series. The second series reversed the adapter order. Rates and p99 are medians of 12 round values. Peak memory is the median of process peak RSS in MiB.

## JSON receipts

Each round used 128 warmup requests followed by 4,096 timed requests.

| Adapter | Requests/s | p99 (ms) | Peak RSS (MiB) |
|:--|--:|--:|--:|
| Shanraq Native | 213,451 | 0.863 | 10.59 |
| Shanraq Hyper | 212,274 | 0.883 | 10.96 |
| Hyper | 212,042 | 0.895 | 10.94 |
| Axum | 192,044 | 0.950 | 11.14 |
| Actix Web | 154,287 | 1.085 | 11.36 |
| Laravel Rust | 97,442 | 1.499 | 15.69 |

## Synthetic payments

Each round used 128 warmup payments followed by 896 timed payments. All six adapters shared the same Shanraq financial engine, authorization checks, accounting rules and three local journals on one disk. Recovery checks ran outside the timed window.

| Adapter | Payments/s | p99 (ms) |
|:--|--:|--:|
| Axum | 18,536 | 7.448 |
| Shanraq Native | 18,455 | 7.882 |
| Hyper | 17,844 | 7.893 |
| Shanraq Hyper | 17,619 | 7.884 |
| Laravel Rust | 16,800 | 7.876 |
| Actix Web | 16,448 | 8.224 |

## Scope and limits

Across all 20 scenarios we completed 1,440 runs and 1,695,744 timed requests with zero errors. We verified 248,832 receipts including warmup. The throughput leader changed between series in 11 scenarios. Small gaps do not establish a consistent winner or predict production capacity.

Only aggregate results were retained for XLIII. The raw rounds cannot be independently recalculated from these tables. The [XXXIX archive](../xxxix/README.md) contains a separate earlier measurement. Running the current suite creates a new comparison.
