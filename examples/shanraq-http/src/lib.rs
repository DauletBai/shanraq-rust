//! Shared example service for the CLI and isolated transport benchmarks.
pub mod api;
#[cfg(feature = "cluster")]
pub mod cluster;
pub mod local;
pub const CONNECTIONS: usize = 16;
