# Dynamic read queries in anonymous blocks

Slice 682 lets a scalar FOR target receive one column from a SELECT or
EXPLAIN SELECT. A read-only EXECUTE INTO assigns the first result value
or NULL when the query returns no rows. Dynamic statements are parsed
through the SQL parser, checked for temporary relations and run against
the staged catalog. Loops retain their step, deadline and memory limits.

The aggregate engine can collect TIDs, and TID arrays support containment
in either direction. Containment ignores repetition and treats a NULL
element in the required array as an unmatched element.

## Verification

Run inside nix-shell with the pinned PostgreSQL installation.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/dynamic_select.py
python3 tests/returning_loop.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The differential tests matched all 11 dynamic read and 23 RETURNING
observations per WAL layout. The dynamic test also verified rejection
of multi-column assignments and DELETE RETURNING without row loss.

Lint passed. The server suite passed 503 tests with six ignored.

## Limits

The query must produce one matching scalar type. Dynamic writes,
USING parameters, STRICT, arbitrary utilities and temporary tables
remain unsupported. On this branch, EXPLAIN requires COSTS OFF.
The upstream BRIN record blocks still require planner settings,
costed plans and lateral unnest with ordinality.
