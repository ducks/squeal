# Sample ordered concatenations in extended statistics

Both WAL layouts matched eleven PostgreSQL observations for a reversed
expression, dropped source attribute, shifted LIKE copy, ANALYZE, restart
and a dependent column drop. Definitions preserve operand order. Samples
track NULL propagation and combined text frequencies without contributing
to integer pair estimates. Only a single binary concatenation with at
least one text column is supported. The opaque expression catalog field
uses Squeal SQL text encoding and does not reproduce PostgreSQL internal
node serialization.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/expression_statistics.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
