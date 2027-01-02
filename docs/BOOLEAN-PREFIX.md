# Ordering after a Boolean unique key

Nullable Boolean and integer pairs can supply ordered scans over a
two-column unique index. Qualified scans use binary search to bind
the leading Boolean and traverse the suffix in the requested
direction. Rebuilding the cached positions after writes preserves
physical tie order, including nulls.

Both WAL layouts matched 30 PostgreSQL 18.7 Boolean prefix checks
and 74 existing unique ordering observations. This path requires
default order and either a complete scan or a positive or negative
Boolean test. Mixed directions retain ordinary sorting.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/boolean_prefix.py
python3 tests/unique_order.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
