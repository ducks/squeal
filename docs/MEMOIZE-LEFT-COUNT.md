# Memoized matches for left join counts

A left-side equality in the ON clause can select matching keys
without losing outer rows. Only one key can pass that condition,
so the first matching probe caches its count for repeats.

Both WAL layouts matched 34 PostgreSQL 18.7 observations. The
comparison disables sequential scans and hash joins for the
left-join section to exercise memoization. Other cost choices can
differ. Cross-input residuals remain outside this left-join path.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/bitmap_count_join.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
