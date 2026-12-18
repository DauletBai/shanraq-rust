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

## Snapshot recovery

Use separate, new paths for each run. The example leaves the image and three original journals there for inspection. Allow at least 110 MiB for 100,000 payments without a baseline. With three voters, full replay appends another 858 bytes per slot and syncs each vote. Reserve additional space and time for that optional pass.

```sh
cargo build --locked --offline --release -p shanraq-recovery --example snapshot
target/release/examples/snapshot ./day-small 1000 8 4 --baseline
target/release/examples/snapshot ./day-medium 10000 8 4
target/release/examples/snapshot ./day-large 100000 8 4
```

Arguments are the new directory, 1–100000 prefix payments, 0–128 later payments, 1–10 campaigns and an optional final full replay. Each synthetic USD 0.01 transfer has a unique ID. A single process visits three file-backed voters sequentially on one disk. It verifies the posting order, reconciliation report, slot count and exchange count after every campaign. There is no network, process startup or failure-detection timer.

CSV values are microseconds unless indicated. Save time includes the majority check, reconciliation, file sync and readback and is reported once per fixture (repeated in each row). The first campaign separately reports the time to reopen all original voter journals. Subsequent campaigns use live voters. No OS caches are flushed. Campaign time includes local image load and validation, election and suffix recovery. The optional full replay runs last, so a single baseline is a diagnostic observation. Do not extrapolate to production failover or steady-state throughput.

## Unified transaction engine

Run from the workspace root on macOS or Linux. Use Python 3.9+ and the locked Rust toolchain dependencies. The harness builds the HTTP sandbox and a Rust client in release mode. It only connects to a private loopback address. All accounts and amounts are synthetic.

```sh
python3 benchmarks/engine.py --smoke
python3 benchmarks/engine.py --rounds 5 > engine-1.json
python3 benchmarks/engine.py --rounds 5 > engine-2.json
python3 benchmarks/engine.py --capacity > capacity.json
cargo test --offline --locked -p shanraq-http --test loopback interrupted_burst
```

Each series rotates 12 cases. Use all ten rounds per case from the two standard reports. Keep smoke and capacity results separate. Check the source digest, power samples, toolchain and host metadata before combining series.

* Each round starts one new server and one writer. Compare memory with three locked voter journals in the same process on one filesystem. This does not measure cross-host replication, TLS or network partitions.
* One, four or sixteen closed-loop workers each send one request at a time. The timed set has 128 distinct payments of KZT 0.01, alternating JSON and pacs.009 IDs. Cold starts at the first payment. Warm adds 16 untimed payments on that book. Neither resets the OS cache. Each request opens an HTTP/1 connection with role authorization and auditing.
* Throughput divides completed new postings by elapsed wall time from barrier release through the last response. Each sample runs from TCP connect through EOF, excluding client payload construction and response checks. Those checks can delay the next request. Samples follow ID order. Sort them for nearest-rank percentiles. Report the median of round rates and percentiles, plus minimum and maximum rates. This short closed-loop test cannot predict sustained open-loop latency.
* A wrong status, reference, balance, sequence or receipt aborts the series. Before retries, the replicated server is killed and reopened with the same book. Reopen time includes process startup, loading all journals, election and replay through address announcement. It excludes subsequent reads. The default HTTP restart now checks the common prefix. Earlier published capacity runs used full replay.
* Retry every ID in the other format, including warm-up IDs. A first XML retry of a JSON posting may add a durable reference. Never count retry replies as new postings. Read every receipt, verify the complete sequence, check for a conflicting amount and confirm both balances again.
* Peak RSS comes from wait4 for the initial server. In-memory runs include retry and verification. Replicated runs also record the restarted server separately. Client memory is excluded. These peaks do not measure individual allocations.
* Capacity fills both books at 16 clients, checks 1,024 replays per book and expects HTTP 503 for entry 1,025. The separate interrupted-burst test submits 16 requests, reads one reply, kills the process and retries all IDs. It makes no assumption about how many of the other payments committed.

## HTTP group commit

```sh
python3 benchmarks/engine.py --compare --smoke
python3 benchmarks/engine.py --compare --rounds 5 > commit-1.json
python3 benchmarks/engine.py --compare --rounds 5 > commit-2.json
python3 benchmarks/engine.py --compare --capacity > full.json
```

The comparison uses one release binary on the same machine. Both cases use a fresh book with three voter journals, the same application queue, a single writer, the same authorization checks and the same payments as the unified transaction engine suite. The case order rotates and reverses in alternate rounds. Keep all samples. Compare at the same client count and temperature.

* `serial-N` uses the individual path with N clients. Each posting checks the ballot and then requests a durable decision from the voters in sequence.
* `replicated-N` uses the default grouped path. Two or more eligible payments share a ballot-checked vote. Active voters write in parallel and each syncs once per group. With one ready request, both cases follow the individual path.
* This comparison measures the combined change in group size, ballot checks and write scheduling. It cannot attribute a speedup to any one mechanism. It is separate from both the in-memory control and the preassembled group benchmark.
* Both cases stop the server after verifying balances and recover the whole book before retrying. The restarted process uses the same mode. Every payment occupies one entry on each voter in a healthy run. A full book still accepts retries. Recovery, retries and the separate capacity run do not contribute to the new-payment rate.

## HTTP restart

```sh
python3 benchmarks/engine.py --recovery --smoke
python3 benchmarks/engine.py --recovery --rounds 4 > restart.json
```

Each round posts 1,008 synthetic payments, kills the server, exports a verified image, posts another 16 and kills the process again. It preserves the three journals before exporting the final image. Each mode receives a byte-identical copy of those journals, checked by SHA-256. A four-round rotation puts each mode in each position once. Smoke uses 32 payments and one round.

* Full replay re-proposes all 1,024 slots. Local restart reconstructs the common prefix. The latest image covers all slots. The earlier image leaves 16 slots to re-propose.
* Time runs from process launch to the HTTP address announcement. Each new process loads all journals and acquires a new ballot. OS caches stay intact. This is a single-host restart, not a power loss or distributed failover test.
* Image export includes the offline process, a new campaign, the synced file and readback. Its duration is separate. File copying, process termination and client checks are outside the restart timer.
* Check balances and journal growth before retrying every payment in the opposite format. Verify all original receipts, the conflict response and the posting limit. Any mismatch aborts the run.

## Distributed HTTP

From the workspace root on macOS or Linux with OpenSSL and Python 3.9+:

```sh
python3 benchmarks/distributed.py --smoke
python3 benchmarks/distributed.py --rounds 4 > distributed.json
```

On macOS add `--require-ac` to require AC power with Low Power Mode off at every sample boundary. Each case uses a fresh writer and three separate voter processes over loopback on one filesystem. Every timed vote requires all three replies. The ordinary two-vote failure drill is separate and stops one voter, then another, before restarting with the original journals and a higher ballot.

The same transparent TCP relay sits on the link to voter 2 in both profiles. It either forwards immediately or waits 4 ms per read from that voter, including TLS setup. This is an injected delay, not a measured RTT. Each round rotates the order of individual and grouped commits. Each uses 16 clients, 64 timed synthetic payments and the same JSON and pacs.009 mix. Cold includes no untimed payments. Warm adds 16. Both start after election and a balance check. The OS cache stays intact. The sample interval runs from connection to HTTP EOF. With 64 samples nearest-rank p99 is the maximum. Compare median round rates, full ranges and median round percentiles.

Before a coordinator restart, verify the three local hash chains and identical command histories. Restart time includes a fresh ballot and full network replay. Verify all receipts and balances after opposite-format retries. Neither restart nor retries enter the timed payment rate.

### Pre-provisioned private machines

Use the [private voter setup](../examples/shanraq-http/README.md#private-voters) with a new dedicated book and no running HTTP writer. The following command writes synthetic payments and consumes ballots 4 and 8. Run it only on disposable test data.

```sh
python3 benchmarks/distributed.py --book synthetic-01 --identity /path/to/writer \
  --peers 10.20.0.10:7400 10.20.0.11:7400 10.20.0.12:7400 > external.json
```

This mode runs a single case. Use `--serial` for individual commits and `--warm` for the untimed prefix. Start with fresh journals and a unique book for each case. It never launches or stops remote processes, injects delay or reads remote files. It checks all replies, receipts and balances. Report machine placement and storage independently. Separate IP addresses do not prove independent hosts.

### Quorum latency

```sh
python3 benchmarks/distributed.py --quorum --smoke
python3 benchmarks/distributed.py --quorum --rounds 4 > quorum.json
```

This paired suite keeps grouping enabled in both policies. It alternates waiting for all replies with returning after two matching durable votes. Both send to all three voters. No timed run may finish with a missing reply. Use the same local relay, warm-up, worker count, payloads, fresh storage and restart checks described above. A warm-up balance check drains outstanding replies before the clock starts.

* `elapsed_ns` and `samples_ns` measure the load client and its HTTP requests. A receipt can arrive while the third vote is in flight.
* `barrier_ns` measures the **whole round** from launching the client through a separate verified balance read. This includes process startup, client teardown, outstanding votes and a quorum check. Do not subtract the clocks to estimate network latency.
* At four outstanding third replies, the writer applies backpressure. The slowest voter can still limit sustained throughput. Do not extrapolate a 64-payment burst to an unlimited stream.
* Outside timing, kill the writer after eight payments with voter 2 down. Restart with voter 0 and stale voter 2, leaving voter 1 offline. Verify the recovered receipts, balances and opposite-format retries. The separate quorum-loss drill checks three HTTP 503 responses.

With dedicated peers, `--quorum` selects the early policy for a single case. Supply new journals for each run. Never combine these results with single-host runs.

## Cross-framework HTTP comparison

The [isolated comparison workspace](cross/README.md) runs Shanraq Rust, Hyper, Axum, Laravel Rust and Actix Web against the same JSON fixture and the same journal-backed payment service. See the [results and raw timings](https://shanraq.com/rust/benchmarks#cross). This optional workspace requires Rust 1.99 and Python 3.11 or later. It adds no web framework dependency to the financial workspace.
