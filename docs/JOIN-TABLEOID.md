# Physical rows in FULL JOIN USING

FULL JOIN USING can join physical tables, including inheritance and range
partition scans. Each physical input supplies a hidden tableoid from the
relation that stored the row. Qualified tableoid references can therefore
identify a partition using a regclass cast. Null extension also applies to
the OID. Wildcard projection omits system attributes and the unqualified
join key is coalesced.

This slice retains the single integer or OID key restriction. It covers
qualified tableoid in FULL JOIN USING. Other joins, ordinary scans, additional
system columns and PL/pgSQL result-set functions are outside this slice.

## Validation

Run from a Nix shell with the pinned PostgreSQL 18.7 reference available.

```sh
cargo build --bin squeal && python3 tests/join_tableoid.py
python3 tests/predicate_plans.py
python3 tests/table_sampling.py
make lint
```

The focused comparison checks relation names, column descriptions, duplicate
keys, unmatched rows on either side, wildcard expansion and empty tables
before and after truncation. The predicate suite also compares two ordinary
tables with repeated and NULL keys on both storage layouts.

All 14 focused observations and all 77 predicate checks per storage layout
matched PostgreSQL. The predicate suite now compares the supported tsquery
conjunction against PostgreSQL too. Its previous expected error was stale.
All 22 sampling checks including derived joins matched before and after restart.
