# Format aggregate arrays in text expressions

Array formatting can consume aggregate outputs as arguments. Text
concatenation uses the same coercion path in aggregate expressions as in
scalar expressions. This allows a generated list to be wrapped in ordinary
text before the client consumes it.

Both WAL layouts matched ten PostgreSQL observations, including empty
input, ordered series input of 1100 rows and a scalar count suffix.
The aggregate path still rejects unsupported non-text concatenations.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/format_array_aggregates.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
