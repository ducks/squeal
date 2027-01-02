# Expand set-valued INSERT targets

An INSERT SELECT without a FROM clause now keeps its SELECT plan when a
direct target is generate_series or unnest. Each expanded row flows through
assignment and uniqueness checks. The existing direct scalar path handles
single-row expressions.

Live PostgreSQL matched nine observations per WAL layout across restart,
including mixed literal and series projections, an empty series, array
expansion and an atomic duplicate failure. Nested set targets in otherwise
scalar expressions are outside this change.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/insert_set_targets.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
