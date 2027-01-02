# Render varchar relabels in heap and foreign checks

Both WAL layouts matched ten PostgreSQL observations for CHECK definitions
on text and varchar, with both pretty and raw output, copied foreign
definitions and recovery. Comparison operands are relabeled only for
direct varchar columns. Arbitrary nested expression coercion remains
outside this slice.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/check_varchar.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
