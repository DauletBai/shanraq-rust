# Shanraq RTGS

One `Day` represents one synthetic business day. Its caller owns the cutoff, opening balances and admission policy. Use one writer and a fixed maximum number of accepted IDs. This module has no network listener, bank connection, clock, role checks or persistent storage.

## Dispatch policy

- `submit(transfer, priority)` validates identifiers, accounts, currency, amount and recipient capacity. It queues valid instructions by sender. Urgent precedes normal. Within each priority the earliest arrival is first. A smaller payment cannot skip an unfunded head of equal priority. Sustained urgent traffic can delay normal payments.
- The engine drains the sender's affordable prefix. Each payment posts immediately in full, in its own journal entry. Newly credited accounts are revisited in posting order. A circular chain without enough liquidity remains blocked. The engine neither nets obligations nor creates overdrafts.
- Queued instructions hold no funds. `reserve(transfer)` creates a separate explicit hold only when that sender has no queue and sufficient available funds. `confirm(id)` posts a held payment. `cancel(id)` removes a waiting item or releases a hold, then rechecks the sender. A credit that no longer fits at dispatch ends as `CreditOverflow` without posting.
- Use `queue(sender)`, `balance(account)`, `status(id)` and `journal()` to inspect the outcome. One submission can settle other instructions. A payment ID binds the entire transfer and its priority or hold mode. Matching retries return the current status, even at capacity or after close. Changed terms conflict. IDs stay occupied until the day is discarded.

## Cutoff and verification

`close()` reconciles the open book, freezes admission and expires all queued items and holds. Released money cannot trigger a late posting. A second close checks the same state again. There is no automatic rollover. Use a new day and independently verified balances for the next session. ID protection is local to a day. A surrounding system must prevent cross-day replay.

`reconcile(entries)` checks a complete ordered posting list against the accepted instructions, expected sequences and live balances. It recomputes both legs, verifies each intermediate balance and totals participant debits and credits in 128-bit minor units. Amounts remain in their account currency. The report separates queued, held, settled, cancelled, expired and overflow outcomes. Treat a reconciliation failure as a reason to stop and inspect the book.

This check assumes trusted opening balances and in-memory instructions. It does not authenticate an external ledger or reconstruct waiting orders after a crash. The example is separate from the immediate HTTP sandbox and the file journal.
