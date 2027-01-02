# Partial indexes over name columns

The immutable predicate binder admits name columns, including qualified
references. Index builds and writes use the typed comparison for each
predicate. Unsupported functions, expressions and index plans retain
their prior limits.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/name_predicates.py
python3 tests/index_predicate_text.py
make lint
```

Lint passed. Both WAL layouts matched 23 observations each. Existing text
predicates passed 16 comparisons, two copies and two restarts. The focused
suite does not establish a complete create_index pass.
