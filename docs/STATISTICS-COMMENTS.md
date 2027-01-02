# Persist extended statistics descriptions through LIKE

Both WAL layouts matched fourteen PostgreSQL observations for comments
on pair and expression statistics, copying with and without comments,
dropping the source, restoring and clearing descriptions. Comments use
the same payload and count limits as relation and constraint descriptions.
Statistics remain restricted to supported two-column and concatenation
definitions.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/statistics_comments.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
