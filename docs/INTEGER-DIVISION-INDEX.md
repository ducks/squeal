# Integer quotient keys

A unique index can evaluate a literal integer divided by an integer
column. Membership tests run first, so a predicate excluding zero
can keep an otherwise unsafe denominator outside the index. Checks
for zero and signed overflow run before constructing key values.

Both WAL layouts matched 18 PostgreSQL 18.7 observations including
failed builds, conflicting quotients, partial predicates and restart.
This change covers int4 division with a constant numerator.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/division_index.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
