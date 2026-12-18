# Longer payment check · 960 timed transfers after 64 warmups

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T14:12:44.397968+00:00 · Now drawing from 'Battery Power', lowpowermode=0

64 clients · previous Native, current Native and current Shanraq Hyper · 24 balanced rounds · 69,120 timed synthetic transfers · 0 errors. Every run verified all 1,024 receipts after restart. These cases have a different duration and are reported separately.

| Transport | Median/s | Min–max | Median round p99 ms | New Native vs row | New Native wins |
|---|---:|---:|---:|---:|---:|
| XXXII Native | 4,736.8 | 3,875.2–5,735.5 | 19.0679 | +4.13% | 14/24 |
| XXXIII Native | 4,932.4 | 4,428.5–5,918.9 | 17.7985 | — | — |
| XXXIII Hyper | 5,020.8 | 3,847.1–5,916.5 | 17.8422 | -1.76% | 11/24 |
