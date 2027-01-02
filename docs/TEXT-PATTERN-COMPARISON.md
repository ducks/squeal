# Text pattern comparisons

The four bytewise pattern inequalities now accept text, varchar and
unknown strings. They preserve trailing spaces and null semantics.
This change leaves fixed-width character padding rules alone.

Both WAL layouts matched 20 PostgreSQL 18.7 observations including
non-ASCII input, nulls, commuted arguments, incompatible types
and restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/text_pattern_comparison.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
