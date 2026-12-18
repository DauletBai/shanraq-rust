# Longer payment check · 960 timed transfers after 64 warmups

Apple M2 · macOS-26.5.2-arm64-arm-64bit-Mach-O · rustc 1.99.0 (b940084d7 2026-09-28) · 2026-12-18T13:33:50.058097+00:00 · Now drawing from 'Battery Power', lowpowermode=0

64 clients · same three binaries as the main experiment · 24 balanced rounds · 69,120 timed synthetic transfers · 0 errors. Every run verified all 1,024 receipts after restart. These cases have a different duration and are reported separately.

| Transport | Median/s | Min–max | Median round p99 ms | New Native vs row | New Native wins |
|---|---:|---:|---:|---:|---:|
| XXX Native | 2,326.5 | 969.2–2,645.5 | 37.7370 | -0.19% | 13/24 |
| XXXI Native | 2,322.0 | 539.2–2,791.7 | 36.2276 | — | — |
| Shanraq Hyper | 2,327.4 | 2,107.6–2,680.9 | 36.7527 | -0.23% | 11/24 |
