//! Shared example service for the CLI and isolated transport benchmarks.
pub mod api;
#[cfg(feature = "cluster")]
pub mod cluster;
pub mod local;
pub mod native;
pub const CONNECTIONS: usize = 16;
