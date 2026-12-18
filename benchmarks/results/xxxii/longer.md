# Longer payment check · 960 timed transfers after 64 warmups

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T13:48:42.839223+00:00 · Now drawing from 'Battery Power', lowpowermode=0

64 clients · same three binaries as the main experiment · 24 balanced rounds · 69,120 timed synthetic transfers · 0 errors. Every run verified all 1,024 receipts after restart. These cases have a different duration and are reported separately.

| Transport | Median/s | Min–max | Median round p99 ms | New Native vs row | New Native wins |
|---|---:|---:|---:|---:|---:|
| XXXI Native | 2,321.9 | 2,144.2–2,589.7 | 38.8301 | +109.68% | 24/24 |
| XXXII Native | 4,868.6 | 4,631.8–5,604.1 | 18.2532 | — | — |
| XXXII Hyper | 5,112.4 | 3,501.6–6,158.3 | 17.1052 | -4.77% | 9/24 |
