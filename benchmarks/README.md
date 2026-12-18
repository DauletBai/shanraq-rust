# Financial benchmarks

Measure the Rust library locally with synthetic USD amounts. Start in the workspace root on macOS or Linux with Rust 1.89+, Python 3.9+ and a writable local temporary directory. After the initial `cargo fetch --locked`, the runner uses the locked dependencies offline.

```sh
python3 benchmarks/run.py --smoke
python3 benchmarks/run.py --rounds 9 > first.json
python3 benchmarks/run.py --rounds 5 > repeat.json
```

Use a quiet, plugged-in machine. Record power policy, filesystem, CPU, Rust version and build settings. The runner invokes the release build once per series with two build jobs. It runs one worker at a time in a fresh temporary directory, rotates case order each round and exits without a report on any failed operation, invariant or child process. A smoke run checks the wiring only. Do not include it in statistics.

| One measured operation | Timed per round | Warm-up | End check |
| --- | ---: | ---: | --- |
| ledger · one direct posting | 50,000 | 5,000 | Each balance after every posting and final journal length |
| rtgs · one immediately funded order | 50,000 | 5,000 | Settled sequences, debit, credit and reconciliation |
| queue · queue an unfunded payment, then fund it | 25,000 | 2,500 | Two postings per cycle, opening balances restored |
| retry · replay a settled ID | 50,000 | 5,000 | The same receipt and only one original posting |
| mirror · one funded RTGS order with synchronous storage | 128 | 16 | Reopen both files and verify the witness and closing balances |
| reopen · replay a complete mirrored book | 128 | 16 | 126 postings, one hold, one queued instruction and the checkpoint |
| failover · rebuild two new files from the standby | 128 | 16 | Same 128-command history, original witness and verified replacements |

A new process starts each round. Cold means no untimed prefix. Warm means the same worker runs the prefix before timing. New payments use disjoint IDs across that boundary. The warm book has more history. Recovery reuses the same seed files, created in a separate process. Operating system caches remain intact. The cold round median describes the whole batch starting cold. See first_ns for the first operation. Neither metric includes process launch, initial account creation, the retry seed or file preparation.

Throughput divides the timed operation count by monotonic elapsed time. Each latency includes input construction, the operation and immediate result checks. The loop also pays for timer reads and sample collection. Final reconciliation, sorting and JSON output are outside the timer. Local failover includes opening, replaying, copying, syncing, verifying and closing files. It excludes incident detection, choosing a leader, network delays and traffic switching. The mirror uses two data file syncs and one witness sync per payment. Device power-loss behavior has not been established.

Each JSON case retains every round, including elapsed time, first call, nearest-rank p50/p95/p99, maximum latency and peak process RSS in bytes from wait4. RSS includes harness, warm-up, history, samples and verification. It is not allocation per transfer. Summary rates and latency percentiles are medians of round values. A combined report concatenates rounds by case before computing medians, averaging the middle pair for an even count. Never average the two series medians. Min and max cover all individual round rates. With only 128 samples, p99 is the second slowest call in the round. Report outliers separately for operational decisions.

These measurements exclude HTTP, authentication, message parsing, external databases, cross-host replication and real payment networks. Operations have different semantics. Only compare runs with equivalent work and durability, keeping the source fingerprint and all rounds. No third-party engine runs in this suite.

## Durable RTGS group size

Run the following from the workspace root. Each full series rotates eight cases across five rounds.

```sh
python3 benchmarks/run.py --groups --smoke
python3 benchmarks/run.py --groups --rounds 5 > group-first.json
python3 benchmarks/run.py --groups --rounds 5 > group-repeat.json
```

Each round times 512 distinct funded payments at a fixed cap of 1, 8, 32 or 128. Warm rounds first issue 128 extra payments. The driver fills a bounded channel with one burst, runs the same single writer with zero extra collection wait, then consumes every reply before starting the next burst. The cap of 1 is the control. The smoke test uses tiny partial bursts to check the path only.

Each receipt latency starts before constructing its instruction and ends when the driver checks the reply. It includes queue, sync and reply costs. The request rate counts payments, never groups. File creation and final verification are outside timing. After reopening both copies against the checkpoint, the worker reconciles balances and resubmits every ID to verify stable sequences and an unchanged checkpoint.

At 128 payments per burst there are only four independent sync cycles per timed round. Their latencies are highly correlated. Treat percentiles as descriptions of these bursts. Sparse arrivals, sustained traffic, independent concurrent clients, cross-host replication and hardware power failure require separate experiments.

## Three-voter replication

Use macOS or Linux, Python 3.9+ with TLS 1.3, a C compiler and OpenSSL 3 on PATH. Fetch locked crates once. From the repository root run these commands with no competing builds.

```sh
python3 benchmarks/cluster.py --smoke
python3 benchmarks/cluster.py --rounds 5 > first.json
python3 benchmarks/cluster.py --rounds 5 > repeat.json
```

Each round starts a new coordinator and three voter processes on one host. They use separate journals on the same filesystem and disposable identities. Each voter syncs its own acceptance before replying. The driver requires all three replies for each measured payment, even though two suffice for consensus. The client submits one funded USD 0.01 transfer at a time and verifies the receipt sequence. Unexpected transport failures or incorrect results abort the series.

Compare a new TLS 1.3 connection per exchange with up to 256 exchanges per authenticated connection to each voter. Both use the same certificate checks, protocol, disk sync and serial order. Case order reverses every round. The timed window contains 256 payments including command construction and receipt checks. Cold starts after the initial campaign with zero warm-up payments. Warm first posts 32 untimed payments. Process launch, key generation and initial campaign are outside the window. Campaign time is recorded separately. OS caches remain intact. The reusable connection can already be open after the campaign.

After timing, isolate voter 2 at the transport boundary for 16 new payments. Time only the explicit catch-up call, including digest checks, disk sync and quorum checks. Then isolate voter 0. The remaining two voters must acknowledge a new payment and an identical retry, without duplicating a posting. Verify closing balances, posting counts and all three log lengths. This is a simulated link interruption, with all processes still running.

The output is a single-element JSON array. Combine both arrays and group by transport and mode. Use the median and full range of round rates. Compute nearest-rank p95 and p99 within each round, then take each column's median across rounds. Each p99 is the third slowest of 256 samples. The repair column is the median duration for the entire gap. Preserve raw samples and power readings. The smoke run checks correctness only.

These results describe serial loopback traffic with synthetic data. They do not measure independent disks, cross-host latency, saturation, failover time or production capacity. See the [protocol and assumptions](../crates/shanraq-recovery/CONSENSUS.md#returning-voters).

## Parallel replication

Use the same setup as [three-voter replication](#three-voter-replication). Enable the parallel suite with the following commands.

```sh
python3 benchmarks/cluster.py --parallel --smoke
python3 benchmarks/cluster.py --parallel --rounds 5 > parallel-1.json
python3 benchmarks/cluster.py --parallel --rounds 5 > parallel-2.json
```

The five cases are sequential and parallel delivery of a single payment, parallel delivery of eight ready payments and sequential and parallel delivery of 32 ready payments. All cases reuse mTLS connections for up to 256 exchanges per voter. Compare equal widths to isolate the effect of sending to three voters concurrently. The sequential single-payment control is measured again in this suite. The original suite uses a shorter window.

Each new process group runs 1,024 measured payments, after either zero or 32 untimed payments. Every measured group requires replies from all three voters. Count one sync per group per voter. Each payment retains its own journal position, sequence check and receipt. The same 16-command repair and rotating-majority drill runs outside the timed window. A single coordinator issues one group at a time. Its three network workers can overlap I/O to separate voters. All processes share one host and filesystem.

Throughput counts payments per second. Each latency sample covers a whole ready group, including creation of commands and verification of all receipts. The driver does not measure time waiting for a group to fill. At width 32 there are only 32 timing samples per round, so nearest-rank p99 equals the slowest group of the round. Pool all ten round rates per case and report the median and full range. Take the median of round percentiles, retaining raw samples. Use the smoke run only for correctness checks.

## Pipelined consensus

Use the [three-voter prerequisites](#three-voter-replication) and the same power profile throughout.

```sh
python3 benchmarks/cluster.py --pipeline --smoke
python3 benchmarks/cluster.py --pipeline --rounds 5 > pipeline-1.json
python3 benchmarks/cluster.py --pipeline --rounds 5 > pipeline-2.json
```

Each timed round contains 4,096 synthetic payments in 32 windows of 128. Cold begins immediately after election. Warm adds two untimed windows. All cases use three parallel mTLS lanes, reusable connections, identical journals and receipt checks. Compare the original submit_batch barrier with submit_ready at the same cap (32 or 64) to isolate pipelining. The adaptive case changes the cap with ready demand. In mixed cases the writer receives successive bursts of 1, 15, 32 and 80 commands per window. Compare those two rows only with each other. The fixed mixed policy takes six exchanges per voter per window and adaptive takes five.

Throughput counts payments. Latency includes command construction through verification of all receipts in a window, excluding arrival times. Compute nearest-rank p95 and p99 within each round (p99 is the maximum of 32 windows). Report medians of rates and percentiles across all ten rounds with full rate ranges. Preserve every sample and the exchange counts. The driver checks every voter acknowledgement, the journal chains, balances, a 16-command link gap and a rotating-majority retry. Only the measured windows count toward throughput. This single-machine test does not predict multi-host performance.

## Consensus I/O

Follow the [three-voter prerequisites](#three-voter-replication). Run on a single machine with unchanged power settings.

```sh
python3 benchmarks/cluster.py --io --smoke
python3 benchmarks/cluster.py --io --rounds 5 > io-1.json
python3 benchmarks/cluster.py --io --rounds 5 > io-2.json
```

The [pipeline timing rules](#pipelined-consensus) apply. Every window has 128 ready payments. Each round times 32 windows after zero or two untimed windows. A fresh coordinator and three voters share one filesystem, use separate journals and reuse authenticated loopback connections. Every measured command must settle in order. The harness verifies all replies, balances, chain links, IDs and the rotated-majority retry. Cases reverse order on alternating rounds.

Compare rows with equal caps. The barrier control calls `submit_batch` for each chunk. The default pipeline and paced pipeline both call `submit_ready` once per window, with at most four rounds or one outstanding round respectively. At 64 only two rounds fit. At 128 one round suffices so only the barrier and paced APIs are shown. The paced policy changes scheduling, never the number of syncs per measured payment group.

The separate catch-up timer measures a gap of 16 commands after throughput timing. Barrier and default pipeline cases use single-slot repair. Paced cases use grouped repair. The harness checks the target received one probe, two prefix reads and either 16 write replies or one. Each case reports its own configured cap, depth and repair write count. Compare each metric separately. Both repair APIs are available independently of scheduling.

Combine the two arrays. Report the median and range of all ten rates per case and temperature, plus medians of round p95, p99 and catch-up time. Each p99 is the slowest window of its round. Preserve raw samples, source digest and power readings. The comparison isolates choices within this build on one host. It cannot establish fault isolation or throughput on separate hosts.
