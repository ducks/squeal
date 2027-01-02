# One-row parallel DISTINCT

For an integer column fixed by one literal equality, workers can stop
as soon as one worker claims the matching row. The coordinator waits
for the workers and emits at most one row. The existing serial limit
path handles frequent keys. For analyzed tables the planner estimates
frequency from the first 128 rows at most. Clustered data can skew the
estimate and change plan selection. Residual filters and expressions
remain outside this parallel optimization.

The first differential test showed PostgreSQL preferred a serial limit
for a common key. After accounting for frequency, both that plan and
the parallel plan for a missing value matched. The tests also check a
rare matching key and a disjunction that must preserve multiple values.

Reproduce from the repository root in nix-shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/parallel_distinct.py && python3 tests/distinct_limit.py && python3 tests/parallel_writes.py && make lint
```

20 parallel DISTINCT, 16 serial limit and 26 parallel write observations
matched PostgreSQL.
Lint passed.
