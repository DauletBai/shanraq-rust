//! Opt-in local diagnostics. Each series has one producer and holds the first
//! 1,024 samples only. No request data, per-request logging or network endpoint.
use std::sync::Mutex;
use std::time::Instant;

const LIMIT: usize = 1024;

#[derive(Default)]
pub(crate) struct Samples(Mutex<Vec<u64>>);

impl Samples {
    const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub(crate) fn record(&self, value: u64) {
        let mut samples = self.0.lock().unwrap();
        if samples.len() < LIMIT {
            samples.push(value);
        }
    }

    pub(crate) fn elapsed(&self, start: Instant) {
        self.record(start.elapsed().as_nanos() as u64);
    }

    fn snapshot(&self) -> Vec<u64> {
        self.0.lock().unwrap().clone()
    }
}

pub(crate) static DRAIN: Samples = Samples::new();
pub(crate) static WAIT: Samples = Samples::new();
pub(crate) static GROUP: Samples = Samples::new();
pub(crate) static SUBMIT: Samples = Samples::new();
pub(crate) static VOTERS: Samples = Samples::new();
pub(crate) static DELIVERY: Samples = Samples::new();

/// Call after draining the HTTP tasks. Journal time is part of submission.
pub fn snapshot() -> serde_json::Value {
    serde_json::json!({
        "queue_ns": WAIT.snapshot(),
        "journal_ns": shanraq_recovery::consensus::journal_timings(),
        "worker_drain_ns": DRAIN.snapshot(),
        "group_size": GROUP.snapshot(),
        "submit_ns": SUBMIT.snapshot(),
        "local_batch_ns": VOTERS.snapshot(),
        "native_delivery_ns": DELIVERY.snapshot(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_samples_are_bounded() {
        let samples = Samples::new();
        for i in 0..LIMIT + 2 {
            samples.record(i as u64);
        }
        assert_eq!(samples.snapshot(), (0..LIMIT as u64).collect::<Vec<_>>());
    }
}
