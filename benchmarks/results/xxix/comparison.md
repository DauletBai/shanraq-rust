# Shanraq Rust · Native HTTP comparison

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28)

Source SHA-256 c87b1e7b911df0f26bc48390001ef4891bc523b4c02d2e222a0a7b4229fe7b65

Series started (UTC) 2026-12-18T12:39:25.158689+00:00 and 2026-12-18T12:41:47.208740+00:00

actix-web 4.24.2, axum 0.8.9, hyper 1.13.1, laravel-rust 0.4.0, shanraq-http 0.1.0, tokio 1.54.2

576 runs · 184,320 timed requests · 0 errors. Each row includes all 12 rounds.
Rates are requests/s. Latencies are medians of per-round percentiles, in ms.
One local HTTP worker per server. One TCP connection per request. Cold starts without HTTP warmup. Warm uses 64 untimed requests. All payment adapters use the same Shanraq backend and three local journals. Results apply only to this host and these routes.

## JSON · 1 concurrent · cold

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Hyper | 14,986.2 | 12,565.4–18,314.0 | 0.062 | 0.073 | 0.087 | 4.89 | 8.56 |
| Shanraq Rust (native) | 14,682.7 | 9,529.7–15,729.5 | 0.064 | 0.075 | 0.091 | 4.87 | 8.38 |
| Axum | 14,669.3 | 13,612.9–16,081.2 | 0.064 | 0.076 | 0.088 | 4.97 | 8.80 |
| Shanraq Rust (Hyper) | 14,358.1 | 9,820.7–15,326.2 | 0.064 | 0.076 | 0.091 | 4.88 | 8.58 |
| Actix Web | 13,680.1 | 5,878.7–16,255.0 | 0.068 | 0.080 | 0.097 | 4.93 | 9.25 |
| Laravel Rust | 13,521.1 | 12,709.9–14,623.9 | 0.069 | 0.083 | 0.103 | 5.46 | 13.21 |

## JSON · 1 concurrent · warm

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Rust (Hyper) | 15,313.3 | 11,431.4–15,775.3 | 0.061 | 0.071 | 0.085 | 4.79 | 8.58 |
| Axum | 15,150.5 | 14,350.7–20,975.0 | 0.063 | 0.071 | 0.080 | 4.91 | 8.79 |
| Shanraq Rust (native) | 15,054.1 | 14,250.8–15,634.1 | 0.062 | 0.072 | 0.085 | 4.97 | 8.39 |
| Hyper | 15,018.1 | 11,535.2–15,870.6 | 0.062 | 0.072 | 0.088 | 5.00 | 8.56 |
| Actix Web | 14,442.7 | 9,441.8–15,264.6 | 0.066 | 0.075 | 0.093 | 4.84 | 9.24 |
| Laravel Rust | 14,029.5 | 13,356.2–19,765.1 | 0.067 | 0.077 | 0.090 | 5.43 | 13.20 |

## JSON · 16 concurrent · cold

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Rust (native) | 39,185.7 | 32,612.6–44,737.0 | 0.395 | 0.485 | 0.582 | 4.68 | 8.62 |
| Axum | 38,968.7 | 33,701.5–40,864.9 | 0.396 | 0.486 | 0.577 | 4.77 | 8.82 |
| Shanraq Rust (Hyper) | 38,560.4 | 33,544.8–46,089.4 | 0.398 | 0.498 | 0.579 | 4.85 | 8.62 |
| Laravel Rust | 37,994.6 | 28,304.2–43,806.4 | 0.399 | 0.530 | 0.773 | 5.37 | 13.25 |
| Hyper | 37,953.0 | 28,799.5–40,019.8 | 0.402 | 0.522 | 0.602 | 4.70 | 8.59 |
| Actix Web | 37,800.9 | 32,828.1–43,340.9 | 0.408 | 0.522 | 0.653 | 4.81 | 9.48 |

## JSON · 16 concurrent · warm

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Rust (native) | 39,162.3 | 29,820.6–43,179.9 | 0.380 | 0.502 | 0.610 | 4.77 | 8.65 |
| Shanraq Rust (Hyper) | 39,129.6 | 19,149.8–41,180.3 | 0.383 | 0.528 | 0.598 | 4.83 | 8.63 |
| Hyper | 39,041.3 | 20,214.6–40,970.7 | 0.388 | 0.491 | 0.616 | 4.82 | 8.59 |
| Laravel Rust | 38,972.8 | 28,639.4–43,855.5 | 0.375 | 0.521 | 0.591 | 5.46 | 13.28 |
| Axum | 38,031.1 | 30,138.4–44,157.9 | 0.384 | 0.510 | 0.588 | 4.81 | 8.83 |
| Actix Web | 37,600.2 | 22,027.6–41,554.8 | 0.408 | 0.502 | 0.582 | 4.86 | 9.48 |

## PAYMENT · 1 concurrent · cold

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Hyper | 123.4 | 118.6–128.9 | 8.907 | 10.050 | 11.902 | 24.70 | 9.81 |
| Axum | 122.8 | 110.0–128.7 | 8.960 | 10.102 | 13.496 | 25.61 | 9.98 |
| Shanraq Rust (Hyper) | 122.6 | 116.0–129.7 | 8.923 | 10.068 | 14.335 | 25.13 | 9.84 |
| Shanraq Rust (native) | 121.2 | 101.5–129.8 | 8.912 | 10.216 | 13.032 | 24.70 | 9.53 |
| Laravel Rust | 121.0 | 104.6–126.2 | 8.957 | 10.502 | 12.885 | 26.59 | 14.23 |
| Actix Web | 120.1 | 115.0–127.5 | 8.945 | 10.107 | 11.718 | 23.69 | 10.41 |

## PAYMENT · 1 concurrent · warm

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Axum | 119.4 | 108.6–122.4 | 8.993 | 10.237 | 14.586 | 25.00 | 10.22 |
| Hyper | 118.4 | 109.6–125.2 | 8.970 | 10.125 | 15.032 | 24.75 | 10.08 |
| Actix Web | 118.2 | 81.6–123.7 | 9.009 | 10.192 | 12.602 | 24.28 | 10.64 |
| Shanraq Rust (Hyper) | 116.4 | 91.1–122.7 | 8.993 | 11.384 | 13.893 | 24.47 | 10.05 |
| Shanraq Rust (native) | 116.3 | 109.5–127.6 | 8.982 | 10.799 | 13.273 | 25.99 | 9.77 |
| Laravel Rust | 114.8 | 61.9–121.7 | 9.013 | 10.161 | 15.274 | 24.81 | 14.48 |

## PAYMENT · 16 concurrent · cold

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Shanraq Rust (native) | 1,186.6 | 940.5–1,299.7 | 13.609 | 15.761 | 15.775 | 24.16 | 9.98 |
| Actix Web | 1,170.7 | 1,072.3–1,594.9 | 13.915 | 16.006 | 16.035 | 24.55 | 11.36 |
| Laravel Rust | 1,169.8 | 1,074.4–1,338.7 | 13.889 | 16.289 | 16.334 | 24.80 | 14.91 |
| Shanraq Rust (Hyper) | 1,162.7 | 244.1–1,227.6 | 14.023 | 16.293 | 16.359 | 24.10 | 10.39 |
| Hyper | 1,161.3 | 346.7–1,283.0 | 14.212 | 16.031 | 16.051 | 25.96 | 10.38 |
| Axum | 1,134.2 | 800.2–1,267.0 | 14.126 | 17.534 | 17.584 | 24.69 | 10.62 |

## PAYMENT · 16 concurrent · warm

| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Actix Web | 1,167.3 | 1,094.5–1,268.1 | 13.809 | 16.023 | 16.053 | 24.88 | 11.59 |
| Axum | 1,148.6 | 1,091.0–1,315.5 | 13.859 | 16.285 | 16.392 | 24.06 | 10.87 |
| Shanraq Rust (native) | 1,147.8 | 1,083.1–1,235.1 | 13.959 | 16.357 | 16.503 | 23.98 | 10.33 |
| Laravel Rust | 1,146.5 | 1,049.4–1,237.7 | 13.429 | 16.182 | 16.253 | 25.45 | 15.17 |
| Hyper | 1,145.9 | 1,054.0–1,354.7 | 13.999 | 16.866 | 16.960 | 24.07 | 10.79 |
| Shanraq Rust (Hyper) | 1,136.9 | 1,056.5–1,287.0 | 13.647 | 16.080 | 16.127 | 23.31 | 10.69 |

## Native relative to the Hyper-backed Shanraq control

Percent changes compare the two 12-round medians. Higher throughput and lower p99 are better. Paired wins count the rounds in which native throughput exceeded the control for the same workload and round index. Positions rotate within each series.

| Workload | Clients | Start | Native/s | Control/s | Rate change | p99 change | Faster rounds |
|---|---:|---|---:|---:|---:|---:|---:|
| json | 1 | cold | 14,682.7 | 14,358.1 | +2.26% | +0.71% | 6/12 |
| json | 1 | warm | 15,054.1 | 15,313.3 | -1.69% | +0.61% | 4/12 |
| json | 16 | cold | 39,185.7 | 38,560.4 | +1.62% | +0.60% | 7/12 |
| json | 16 | warm | 39,162.3 | 39,129.6 | +0.08% | +2.02% | 7/12 |
| payment | 1 | cold | 121.2 | 122.6 | -1.17% | -9.09% | 6/12 |
| payment | 1 | warm | 116.3 | 116.4 | -0.04% | -4.46% | 6/12 |
| payment | 16 | cold | 1,186.6 | 1,162.7 | +2.05% | -3.57% | 8/12 |
| payment | 16 | warm | 1,147.8 | 1,136.9 | +0.96% | +2.33% | 6/12 |

## Allocation checks

In a separate Rust unit test, serialization of PAY-42 required 1 allocation (128 bytes requested) instead of 10 (825 bytes) with an intermediate JSON value. The borrowed parser, route selection and response header formatting together counted zero allocations over 1,000 iterations with preallocated storage. These checks exclude I/O, owned headers, asynchronous tasks and ledger work. The normal allocator was used for timing.
