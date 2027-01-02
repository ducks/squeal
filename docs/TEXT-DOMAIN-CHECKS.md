# Text domain comparisons

Text domains support CHECK with VALUE compared for equality or
inequality to a string literal. SQL nulls satisfy the check. The
stored definition includes the comparison and its literal. The
registry accounts for the literal when checking catalog size.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/text_domain_checks.py
make lint
```

PostgreSQL 18.7 matched 16 observations per WAL layout, including
rejection of invalid casts and inserts after restart. General string
expressions, collation-sensitive ordering and arbitrary domain
predicates remain outside this slice.
Lint passed.
