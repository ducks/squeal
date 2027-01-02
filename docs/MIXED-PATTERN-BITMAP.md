# Pattern operator classes in composite bitmaps

A bitmap count can use an ordinary key alongside a pattern
operator-class key for the same column. The scan maps each bound
to its compatible key position, checks stored positions and
rechecks the selected heap rows. Partial and expression indexes
remain outside this path. The scan still walks the whole index.

Both WAL layouts matched 31 PostgreSQL 18.7 observations including
the bitmap plan, aggregate result and restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/text_pattern_comparison.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
