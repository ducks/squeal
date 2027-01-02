# Index order for plain DISTINCT

With hash aggregation disabled, the executor can use a covering integer
index for multi-column DISTINCT. It appends the remaining output keys to
the requested order before considering index ordering. It sorts within
presorted groups for partially ordered derived inputs and restores the
requested ordering after removing duplicates. EXPLAIN uses the same plan.

Filters, descending keys, pagination and non-column expressions stay on
their existing paths. Parallel DISTINCT and aggregate subquery plans remain
separate work. The differential comparison checks the entire row set and
the ordered key sequence when ties have no requested secondary order.

Run in nix-shell at the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal
python3 tests/distinct_plan.py && python3 tests/select_distinct_on.py && python3 tests/distinct_limit.py && make lint
```

All 14 new observations, 76 DISTINCT ON checks on each WAL layout
and 16 single-value checks matched PostgreSQL.
Lint passed.
