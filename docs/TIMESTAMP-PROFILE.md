# Independent timestamp schedule audit

The PostgreSQL 18.7 timestamp script creates TIMESTAMP_TBL and supplies all its
rows. Its other row sources are built-in input diagnostics, literal values,
derived tables and generate_series. It uses the runner's standard session
settings and needs no objects from a previous regression file. The audit
therefore admits this file to the standalone profile.

Both dependency checks passed with `cargo test --bin squeal-regress standalone`.
The unchanged script passed on an empty reference database with
`cargo build --bin squeal-regress && target/debug/squeal-regress run --engine reference --reference-build .cache/core-reference --profile timestamp`.
This confirms the audit. It earns no Squeal credit. Squeal's own score requires
an output match on the unchanged schedule.
