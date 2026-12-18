use super::*;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

/// Limits pending record bytes and the unwitnessed suffix allowed at failover.
pub const MAX_GROUP: usize = 128;

/// Send over a bounded sync_channel to a single writer. A disconnected reply
/// means outcome unknown. Reconcile before retrying with the same instruction.
pub struct Submission<'a> {
    command: Command<'a>,
    reply: Sender<Result<Outcome, Error>>,
}

impl<'a> Submission<'a> {
    pub fn new(command: Command<'a>) -> (Self, Receiver<Result<Outcome, Error>>) {
        let (reply, result) = mpsc::channel();
        (Self { command, reply }, result)
    }
}

impl MirroredDay {
    // Inner errors reject one instruction. Outer errors abort the writer and
    // suppress ALL receipts, including retries of earlier staged instructions.
    pub(super) fn stage(
        &mut self,
        command: Command<'_>,
        next: &mut Checkpoint,
        mut append: impl FnMut(Record, [u8; 32]),
    ) -> Result<Result<Outcome, Error>, Error> {
        let closing = matches!(command, Command::Close);
        match command.apply(&mut self.day) {
            Ok((outcome, record)) => {
                if let Some(bytes) = record {
                    *next = next.next(&bytes);
                    append(bytes, next.digest);
                }
                Ok(Ok(outcome))
            }
            Err(Error::Business(shanraq_rtgs::Error::Reconciliation)) => {
                Err(Error::RecoveryRequired)
            }
            Err(_) if closing => Err(Error::RecoveryRequired),
            Err(e @ (Error::InvalidId | Error::Business(_))) => Ok(Err(e)),
            Err(e) => Err(e),
        }
    }

    /// Execute 1..=MAX_GROUP independent commands in order. Business errors
    /// occupy their input slot. This shares syncs, not transaction semantics:
    /// recovery may observe a committed prefix after a failed call.
    pub fn commit_group(
        &mut self,
        commands: Vec<Command<'_>>,
    ) -> Result<Vec<Result<Outcome, Error>>, Error> {
        self.day()?;
        let n = commands.len();
        if !(1..=MAX_GROUP).contains(&n) {
            return Err(Error::InvalidGroupSize);
        }
        let mut records = Vec::with_capacity(n * command::SIZE);
        let mut digests = Vec::with_capacity(n * 32);
        let mut results = Vec::with_capacity(n);
        let mut next = self.head;
        self.disabled = true;
        for command in commands {
            results.push(self.stage(command, &mut next, |bytes, hash| {
                records.extend_from_slice(&bytes);
                digests.extend_from_slice(&hash);
            })?);
        }
        if !records.is_empty() {
            self.publish(&records, &digests, next)?;
        }
        self.disabled = false;
        Ok(results)
    }

    /// Wait for one submission, then collect up to cap within a single window.
    /// Zero wait drains only available work. A disconnected, empty input returns
    /// zero. On writer failure drop the receiver to disconnect queued callers.
    pub fn commit_next(
        &mut self,
        input: &Receiver<Submission<'_>>,
        cap: usize,
        wait: Duration,
    ) -> Result<usize, Error> {
        self.day()?;
        if !(1..=MAX_GROUP).contains(&cap) {
            return Err(Error::InvalidGroupSize);
        }
        let Ok(first) = input.recv() else {
            return Ok(0);
        };
        let start = Instant::now();
        let mut commands = Vec::with_capacity(cap);
        let mut replies = Vec::with_capacity(cap);
        commands.push(first.command);
        replies.push(first.reply);
        while commands.len() < cap {
            let item = if wait.is_zero() {
                input.try_recv().ok()
            } else {
                let Some(left) = wait.checked_sub(start.elapsed()) else {
                    break;
                };
                input.recv_timeout(left).ok()
            };
            let Some(item) = item else { break };
            commands.push(item.command);
            replies.push(item.reply);
        }
        let results = self.commit_group(commands)?;
        let count = results.len();
        for (reply, result) in replies.into_iter().zip(results) {
            // A departed caller cannot cancel a committed payment.
            let _ = reply.send(result);
        }
        Ok(count)
    }
}
