# C-collated text predicates

Partial index predicates can compare text cast from an integer or
Boolean column using C ordering. Catalog definitions preserve an
explicit collation on the argument. Cast validation remains limited
to direct inputs whose text representation is independent of
session date, time and locale settings.

Both WAL layouts matched 16 PostgreSQL 18.7 observations including
partial unique enforcement, definitions and restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/collated_predicate.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
