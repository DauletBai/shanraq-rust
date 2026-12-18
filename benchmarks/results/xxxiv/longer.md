# Longer payment check · 960 timed transfers after 64 warmups

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T14:31:05.045327+00:00 · Now drawing from 'Battery Power', lowpowermode=0

64 clients · previous Native, current Native and current Shanraq Hyper · 24 balanced rounds · 69,120 timed synthetic transfers · 0 errors. Every run verified all 1,024 receipts after restart. These cases have a different duration and are reported separately.

| Transport | Median/s | Min–max | Median round p99 ms | New Native vs row | New Native wins |
|---|---:|---:|---:|---:|---:|
| XXXIII Native | 5,161.6 | 4,500.0–6,033.1 | 17.9442 | +0.98% | 13/24 |
| XXXIV Native | 5,212.3 | 4,720.5–5,928.7 | 17.7932 | — | — |
| XXXIV Hyper | 5,110.8 | 4,544.7–5,814.0 | 17.8954 | +1.99% | 14/24 |
