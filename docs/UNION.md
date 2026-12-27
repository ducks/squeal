# UNION

Slice 011b128 combines up to 16 SELECT arms. Each arm
binds against its own sources. UNION and UNION DISTINCT remove duplicate
rows, including repeated NULLs. UNION ALL preserves multiplicity. Mixed
chains combine from left to right. Column names come from the first
arm and each pair of arms uses the engine's common type resolver.

ORDER BY accepts result names and ordinals. LIMIT and OFFSET apply after
the set operation. Unordered UNION ALL can stop as soon as a page is
full. Other plans buffer the inputs, charging up to 10,000 rows and
32 MiB across the arms, including duplicates before elimination.
Prepared queries share parameter inference and retain a snapshot of
the sources across all arms. References to the same table share one
snapshot charge.

Stored UNION views,
INTERSECT and EXCEPT remain unsupported. The binder rejects conversions
that would move type changes ahead of an earlier DISTINCT. Without an
ORDER BY, row order may differ from PostgreSQL.

## Verification

Run in the project Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
cargo build --bin squeal && python3 tests/union.py
make lint test
cargo test --bin squeal union
```

The PostgreSQL comparison covers direct and group-based tag assignments,
views as inputs, multiple columns, NULLs, type promotion, aliases, errors,
global pagination and named extended queries. Unit checks cover snapshot
retention and charging, input and arm limits, and early termination.

All 68 observations matched the reference, including four prepared
conversations. Both UNION unit tests passed. The broader run passed
410 server tests (six ignored), seven runner tests and 24 Python tests.

## Parenthesized arms

Slice 011b145 handles parenthesized SELECT terms at statement start and
after UNION. A local ORDER BY, LIMIT, OFFSET or inner set operation runs
through a derived SELECT before the surrounding set operation. This
also means unknown literals in those wrapped terms resolve to text
before the outer UNION. The existing subquery budget applies.

Run the commands above and `python3 tests/derived_tables.py`. The probes
matched 79 UNION and 42 derived table observations, including the 14-arm
flag usage pattern and a prepared query with two independent limits.
