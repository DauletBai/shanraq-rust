# Three-voter settlement prototype

Use a fresh book ID for each cluster and business day. Provision voters 0, 1 and 2 once with the same opening balances, currency and ID limit. Each voter locks its own file and syncs its promises and accepted values before replying. Use Voter::open after a restart. Never substitute an empty file for a missing voter.

## Choosing commands

The design follows the majority and highest-accepted-value rules in [Paxos Made Simple](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf). One prepare covers all slots. The caller assigns strictly increasing, unique, nonzero ballot numbers across restarts. A campaign must collect at least two promises. Each promise reports the length of that voter's accepted history. For each position up to the longest history the coordinator reads the votes, selects the highest accepted ballot and proposes that command again. It only proceeds after a majority stores the value. Losing a voter removes it from the campaign until a new prepare and replay.

The coordinator processes new commands serially. Every wire-encodable command, including a duplicate or a business rejection, takes one log position. The settlement engine applies the ordered command after quorum and determines its outcome. A log position is distinct from a posting sequence. Invalid identifiers fail before voting. Keep the command, original ID and business day stable when retrying. An unconfirmed command can still be chosen by a later ballot.

A higher ballot that obtains a majority prevents older ballots from deciding new slots. Any two majorities intersect. A coordinator that cannot establish the outcome stops. Discard it and campaign again with a higher ballot. A local day view represents a decided prefix and can be stale. Consult the newly recovered coordinator before reconciling.

## Boundaries

* Fixed membership, trusted non-Byzantine participants and an ordered, request-bound transport with timeouts. The example checks the peer endpoint and binds only to loopback. Digests detect mismatch and corruption. They provide no authentication or confidentiality.
* Logs assume durable sync and no rollback. Torn or damaged records fail closed. Keep the original files and stop if a majority is lost. A cleanly truncated suffix requires external evidence to detect. The prototype has no automatic repair or membership changes.
* The operator supplies ballots. There is no election timer, lease or automatic failover. Recovery replays the entire history. Retain bounded test data. Logs grow with attempts and campaigns, and voters store accepted values in memory.
* Single-host process crashes and simulated link failures do not establish power-loss survival or independent-site availability. No live funds or public service. Group commit and the local witness are separate experiments.

Run `cargo test --locked --offline -p shanraq-recovery consensus` to exercise the protocol without network services.
