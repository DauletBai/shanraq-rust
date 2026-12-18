# XXXIII validation

Rust 1.97.0 workspace tests with all features passed (141 tests). A second run with the Native HTTP transport passed 28 tests. Formatting, Clippy and the 96-case smoke run passed. Measured builds used Rust 1.99.0, two build jobs and the locked cross-workspace dependencies.

The [comparison](comparison.md) uses two complete mirrored series. The [longer check](longer.md) rotates the previous Native build and the two candidate transports. All 435 power samples across these three runs reported battery power with Low Power Mode off. The candidate fingerprint matched across tests. All paired participants used the same load generator. The paired experiment changes the queue limit, drain policy and worker lifetime together.

A separate instrumented Native process with 64 clients handled 1,024 synthetic payments in 33 submissions. Group sizes ranged from 1 to 48, with a median of 16. The JSON in profile.json.gz holds the diagnostic sample. It is excluded from the rankings. See the [profiling instructions](../../cross/README.md#native-latency-profile).
