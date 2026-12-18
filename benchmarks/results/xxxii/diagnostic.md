# Native stage samples · diagnostic builds

Six cold 64-client sessions per build. 1,024 synthetic payments per session, no warmup. Each cell shows the median of six run-level statistics. Percentiles use nearest ranks. Queue and socket delivery are per request, submission is per group, and parallel local journal work is nested within submission for groups of at least two. Percentiles cannot be added. These runs are separate from the release comparison.

| Build | Groups per session | Stage | p50 ms | p99 ms |
|---|---:|---|---:|---:|
| before | 65 | queue_ns | 16.2310 | 28.8900 |
| before | 65 | submit_ns | 5.9445 | 10.9893 |
| before | 65 | local_batch_ns | 5.8142 | 10.5204 |
| before | 65 | native_delivery_ns | 0.0053 | 0.0512 |
| before | 65 | client | 22.1715 | 38.2766 |
| final | 33 | queue_ns | 5.4497 | 9.3501 |
| final | 33 | submit_ns | 6.0616 | 9.8140 |
| final | 33 | local_batch_ns | 5.7861 | 9.5749 |
| final | 33 | native_delivery_ns | 0.0031 | 0.0100 |
| final | 33 | client | 11.9001 | 20.2089 |
