# Local RTGS recovery

Use this optional Rust 1.89 adapter to rehearse a lost primary file, an interrupted writer or an offline restore. Only use synthetic accounts in a private directory on a local filesystem. The existing in-memory Day, HTTP sandbox and posting-only file ledger are separate.

## Reproduce the drill

From the workspace root with dependencies cached, run

```sh
work=$(mktemp -d)
cargo run --locked --offline -p shanraq-recovery --example failover -- "$work"
cargo test --locked --offline -p shanraq-recovery
```

The example leaves its files in the new directory for inspection. The five CSV rows show a USD 400 hold and a USD 700 payment waiting on a USD 1,000 balance. After the primary goes offline the standby supplies both instructions. Releasing the hold settles the payment. A retry returns posting 1. The drill closes the day, backs it up and restores the same report into a fresh set of files. It retains checkpoints in memory for illustration.

## Commit contract

1. Start with a unique book ID, an opening account list and an accepted-ID limit. Retain these inputs separately. The SHA-256 header binds the format, ID, limit and sorted account names, currencies and amounts. Each file starts with the same 32-byte header.
2. Call `Book::create` with three unused paths. The writer holds exclusive file locks including the **same witness file** throughout normal operation and failover. Never unlink or replace locked paths. Only the wrapper mutates the day.
3. Submit, reserve, confirm, cancel or close. The existing RTGS rules apply privately. Rejections and matching retries add no records. One command may release multiple queued transfers. Command count and posting count measure different things.
4. For each change the writer appends a fixed 204-byte command to **each** data file and syncs both. The witness then receives a 32-byte SHA-256 digest of the previous digest, big-endian command number and command bytes. Only after the witness sync succeeds can the caller observe success. A day has at most twice the ID limit plus one command. Recovery streams the files and reconstructs the in-memory day, including priority order, retry identities, holds and cutoff.
5. Keep current `checkpoint()` values in independent trusted storage. Persist the latest value before reporting completion outside this prototype if rollback detection matters. A checkpoint covers its prefix only. A valid older backup plus an older trusted value can hide a lost suffix. Hashes do not authenticate a writer. Files contain plaintext.

## Recovery procedures

| Incident | Procedure |
| --- | --- |
| Normal restart or a lost reply | Call `Book::open` with the latest independently retained checkpoint. Both files must match the full witness. A later valid commit is replayed. Reconcile and retry with the original ID, terms and priority. |
| Write or sync error | Stop serving. The handle blocks reads and writes after an uncertain commit. Drop the writer, retain the files and check the witness before deciding whether to retry. |
| Primary lost or a data tail interrupted | Stop the old writer. Call `Book::failover` with the **original witness**, a surviving copy and two unused data paths. The witnessed prefix must verify and reconcile. At most one extra, unwitnessed command or fragment is left behind in the original file. Both replacement files are synced and checked by reading them back. Investigate any suspected witness rollback before proceeding. |
| Backup | Call `backup` with a fresh path. This pauses submissions and copies the full command history. Keep the verified backup off-host with separate trusted inputs and checkpoint custody. A snapshot becomes stale at the next change. |
| Damaged or missing witness | Ordinary restart and failover stop. Fence every old writer externally. In isolation, use `Book::restore_offline` with three fresh paths and a backup matching an independently trusted **exact latest** checkpoint. Check the report before selecting the new files. If the latest state cannot be established, stop and investigate. |

A failed setup may leave partial output files. Preserve them for investigation and retry with new paths. Local advisory locks coordinate cooperating writers only. This design assumes an intact witness for failover and trusted, stable directories and storage semantics. The two copies can share a failure domain. There is no network consensus, automatic leader election, distributed fencing, cross-day replay protection or guaranteed recovery time. Tests include a child process exiting without destructors and an injected file write failure. Hardware power loss and multi-host partitions remain untested.
