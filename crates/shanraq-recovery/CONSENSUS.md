# Three-voter settlement prototype

Use a fresh book ID for each cluster and business day. Provision voters 0, 1 and 2 once with the same opening balances, currency and ID limit. Each voter locks its own file and syncs its promises and accepted values before replying. Use Voter::open after a restart. Never substitute an empty file for a missing voter.

## Choosing commands

The design follows the majority and highest-accepted-value rules in [Paxos Made Simple](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf). One prepare covers all slots. In manual mode the caller assigns strictly increasing, unique, nonzero ballot numbers across restarts. A campaign must collect at least two promises. Each promise reports the length of that voter's accepted history. For each position up to the longest history the coordinator reads the votes, selects the highest accepted ballot and proposes that command again. It only proceeds after a majority stores the value. Losing a voter removes it from the campaign until a new prepare and replay.

The coordinator processes new commands serially. Every wire-encodable command, including a duplicate or a business rejection, takes one log position. The settlement engine applies the ordered command after quorum and determines its outcome. A log position is distinct from a posting sequence. Invalid identifiers fail before voting. Keep the command, original ID and business day stable when retrying. An unconfirmed command can still be chosen by a later ballot.

A higher ballot that obtains a majority prevents older ballots from deciding new slots. Any two majorities intersect. A coordinator that cannot establish the outcome stops. Discard it and campaign again with a higher ballot. A local day view represents a decided prefix and can be stale. Consult the newly recovered coordinator before reconciling.

## Automatic failover

Use a dedicated book and fresh credentials per cluster. Keep manual and automatic campaigns separate. Start one `Election` per candidate ID (0, 1 or 2) and call `tick` regularly with a monotonic Instant. Use the same base timeout, comfortably longer than a network round. A serving coordinator checks for a majority with heartbeats. Each standby probes voters for durable promises and volatile activity counters. Observing fresh activity for the same ballot on two voters postpones campaigning. Probes and heartbeats do not append to the journals.

After a quiet interval of (ID + 1) times the base timeout, a candidate that sees two voters advances past the highest observed ballot. Its low two bits encode its identity. Successful prepares require a strict increase at two voters, so a restarted contender cannot reuse a previously successful ballot. Overflow stops the attempt. The winner replays accepted commands before reporting leadership. A campaign or replay may be interrupted and retried. Inspect any storage or consistency error before proceeding.

Timing controls progress only. Two processes may briefly believe they lead. Every command still requires two acceptances in its ballot. A failed heartbeat majority clears the local role. A write with missing acknowledgements clears it too and returns `UnknownOutcome`. Wait for recovery and retry the same ID and payload. Never treat the local role or balance as a lease or a linearizable read. Repeated partitions or a long replay can delay progress indefinitely.

## Mutual TLS

Run `python3 crates/shanraq-recovery/examples/automatic.py` from the repository root after fetching the locked dependencies. The launcher needs Python 3.9+ with TLS 1.3 and OpenSSL 3 on PATH. It creates a private temporary CA and one-day certificates, removes the signing key and runs local processes under one OS account. The script simulates identities, not machine isolation. Never copy its keys into a service.

The optional `mtls` transport uses rustls TLS 1.3, explicit CA roots, mandatory client certificates, exact leaf pinning in ID order and ALPN `shanraq-rtgs/1`. Each voter certificate needs the DNS name `voter-<id>.shanraq.test`. Assign distinct keys and leaves to each role. A voter checks the authenticated proposer against the ballot before passing a command to storage. No early data, session reuse or plaintext fallback. Each request uses a fresh connection with a deadline for socket operations. Disk sync can outlast the deadline. Stop the voter on a storage error.

The drill checks missing credentials, an unlisted client signed by the same CA and a proposal for another candidate's ballot. It then kills the leader and a voter, verifies retry and a new posting, removes a second voter and checks demotion. Cold restart replays both postings. The ring provider uses classical key exchange. There is no live certificate rotation, key isolation, site redundancy, protection against compromised participants or network performance claim.

## Boundaries

* Fixed membership, trusted non-Byzantine participants and an ordered, request-bound transport with timeouts. The manual quorum example uses plaintext loopback. Digests detect mismatch and corruption. Use the separate mutual TLS exercise for peer authentication.
* Logs assume durable sync and no rollback. Torn or damaged records fail closed. Keep the original files and stop if a majority is lost. A cleanly truncated suffix requires external evidence to detect. The prototype has no automatic repair or membership changes.
* The manual coordinator takes an operator-supplied ballot. Recovery replays the entire history. Retain bounded test data. Logs grow with attempts and campaigns, and voters store accepted values in memory.
* Single-host process crashes and simulated link failures do not establish power-loss survival or independent-site availability. No live funds or public service. Group commit and the local witness are separate experiments.

Run `cargo test --locked --offline -p shanraq-recovery consensus` to exercise the protocol without network services.
