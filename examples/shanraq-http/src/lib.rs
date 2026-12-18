//! Shared example service for the CLI and isolated transport benchmarks.
pub mod api;
#[cfg(feature = "cluster")]
pub mod cluster;
#[cfg(feature = "latency-profile")]
pub mod latency;
pub mod local;
pub mod native;
pub const CONNECTIONS: usize = 16;

/// The bounded payment queue is independent of the number of open sockets.
pub const SESSION_LIMIT: usize = 64;

/// Explicit high-concurrency option. Never exceed the consensus batch bound.
pub const BURST_LIMIT: usize = 128;
const _: () = assert!(BURST_LIMIT <= shanraq_recovery::MAX_GROUP);
