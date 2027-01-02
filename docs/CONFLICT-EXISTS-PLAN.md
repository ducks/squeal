# EXPLAIN for conflict EXISTS

Resolve the inner and outer equality fields, using the target alias or
EXCLUDED as appropriate. The logical plan reports a sequential scan when no
leading B-tree key is available and prefers the newest matching covering
key for equivalent paths. This models simple integer probes. Execution
materializes the inner membership set. There is no general cost model for
choosing between arbitrary indexes here. Additional filters, JSON subplans
and disabled index paths are outside this slice.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/conflict_exists.py && python3 tests/conflict_explain.py && python3 tests/conflict_batch.py && make lint
```

Matched PostgreSQL 18.7 on 23 EXISTS observations, 31 other conflict plans
and 35 batch conflict checks. Lint passed.
