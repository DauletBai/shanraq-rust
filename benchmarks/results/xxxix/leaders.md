# HTTP leaders · XXXIX

Twelve rounds per cell. Highest median rate and lowest median latency, peak RSS and startup. Ties receive one count each. Counts weight each case equally and do not measure statistical significance. The programs share one payment engine. [All medians and ranges](comparison.md).

| Case | Rate | p50 | p95 | p99 | Peak RSS | Start |
|---|---|---|---|---|---|---|
| JSON · 1 · cold · keep | Shanraq Native | Shanraq Native | Shanraq Native | Shanraq Native | Shanraq Native | Shanraq Native |
| JSON · 1 · warm · keep | Shanraq Native | Shanraq Native | Shanraq Native | Shanraq Native | Shanraq Native | Shanraq Native |
| JSON · 16 · cold · keep | Shanraq Native | Shanraq Hyper | Shanraq Native | Shanraq Hyper | Shanraq Native | Shanraq Hyper |
| JSON · 16 · warm · keep | Shanraq Native | Hyper | Hyper | Hyper | Shanraq Native | Shanraq Native |
| JSON · 16 · cold · close | Shanraq Hyper | Shanraq Hyper | Axum | Hyper | Shanraq Native | Shanraq Hyper |
| JSON · 16 · warm · close | Axum | Axum | Shanraq Hyper | Shanraq Hyper | Shanraq Native | Shanraq Native |
| JSON · 64 · cold · keep | Shanraq Native | Shanraq Native | Shanraq Native | Hyper | Shanraq Native | Shanraq Native |
| JSON · 64 · warm · keep | Hyper | Hyper | Shanraq Native | Shanraq Native | Shanraq Native | Hyper |
| JSON · 128 · cold · keep | Shanraq Hyper | Shanraq Hyper | Shanraq Hyper | Shanraq Hyper | Shanraq Native | Shanraq Native |
| JSON · 128 · warm · keep | Shanraq Native | Shanraq Native | Shanraq Hyper | Shanraq Native | Shanraq Native | Hyper |
| PAYMENT · 1 · cold · keep | Laravel Rust | Laravel Rust | Axum | Axum | Shanraq Native | Actix Web |
| PAYMENT · 1 · warm · keep | Shanraq Native | Shanraq Native | Hyper | Hyper | Shanraq Native | Hyper |
| PAYMENT · 16 · cold · keep | Axum | Shanraq Native | Axum | Axum | Shanraq Native | Shanraq Native |
| PAYMENT · 16 · warm · keep | Axum | Actix Web | Hyper | Axum | Shanraq Native | Axum |
| PAYMENT · 16 · cold · close | Laravel Rust | Laravel Rust | Laravel Rust | Laravel Rust | Shanraq Native | Axum |
| PAYMENT · 16 · warm · close | Hyper | Shanraq Hyper | Hyper | Axum | Shanraq Native | Shanraq Native |
| PAYMENT · 64 · cold · keep | Axum | Hyper | Axum | Axum | Shanraq Native | Hyper |
| PAYMENT · 64 · warm · keep | Hyper | Axum | Shanraq Hyper | Laravel Rust | Shanraq Native | Actix Web |
| PAYMENT · 128 · cold · keep | Axum | Laravel Rust | Hyper | Hyper | Shanraq Native | Shanraq Native |
| PAYMENT · 128 · warm · keep | Axum | Hyper | Hyper | Hyper | Shanraq Native | Shanraq Native |

| First places | Rate | p50 | p95 | p99 | Peak RSS | Start |
|---|---:|---:|---:|---:|---:|---:|
| Shanraq Native | 7 | 6 | 5 | 4 | 20 | 10 |
| Shanraq Hyper | 2 | 4 | 4 | 3 | 0 | 2 |
| Hyper | 3 | 4 | 6 | 6 | 0 | 4 |
| Actix Web | 0 | 1 | 0 | 0 | 0 | 2 |
| Axum | 6 | 2 | 4 | 5 | 0 | 2 |
| Laravel Rust | 2 | 3 | 1 | 2 | 0 | 0 |

## Direct Hyper · historical comparison

Matched workloads in XXXIV and XXXIX. The Hyper version is unchanged. The shared payment writer changed and the sessions ran at different times. Differences do not isolate a Hyper library improvement. No earlier 128-client baseline.

| Case | Earlier/s | Current/s | Change | Earlier p99 ms | Current p99 ms |
|---|---:|---:|---:|---:|---:|
| JSON · 1 · cold · keep | 47,559.6 | 47,769.4 | +0.4% | 0.032 | 0.031 |
| JSON · 1 · warm · keep | 48,213.3 | 48,361.9 | +0.3% | 0.029 | 0.030 |
| JSON · 16 · cold · keep | 164,036.1 | 162,517.2 | -0.9% | 0.583 | 0.656 |
| JSON · 16 · warm · keep | 205,179.7 | 201,185.7 | -1.9% | 0.111 | 0.105 |
| JSON · 16 · cold · close | 38,621.8 | 37,801.9 | -2.1% | 0.607 | 0.667 |
| JSON · 16 · warm · close | 40,022.6 | 40,130.1 | +0.3% | 0.498 | 0.498 |
| JSON · 64 · cold · keep | 197,985.5 | 195,499.8 | -1.3% | 1.343 | 1.583 |
| JSON · 64 · warm · keep | 211,110.9 | 210,887.4 | -0.1% | 0.441 | 0.437 |
| PAYMENT · 1 · cold · keep | 130.2 | 182.7 | +40.3% | 11.787 | 9.931 |
| PAYMENT · 1 · warm · keep | 123.9 | 179.9 | +45.3% | 10.968 | 9.636 |
| PAYMENT · 16 · cold · keep | 1,164.5 | 2,174.2 | +86.7% | 16.733 | 12.610 |
| PAYMENT · 16 · warm · keep | 1,159.4 | 2,210.1 | +90.6% | 16.049 | 8.935 |
| PAYMENT · 16 · cold · close | 1,179.9 | 1,834.8 | +55.5% | 16.370 | 13.735 |
| PAYMENT · 16 · warm · close | 1,101.3 | 1,853.3 | +68.3% | 16.223 | 10.177 |
| PAYMENT · 64 · cold · keep | 5,404.1 | 7,534.1 | +39.4% | 16.190 | 12.522 |
| PAYMENT · 64 · warm · keep | 5,277.7 | 8,655.3 | +64.0% | 16.948 | 8.108 |
