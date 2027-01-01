# Scalar subqueries in INSERT VALUES

Slice 648 lets a VALUES expression read a single column from a nested
SELECT. Zero rows yield NULL. A second row raises SQLSTATE 21000 and
aborts the batch. A second column raises 42601 at the opening parenthesis.
Expressions run lazily, so COALESCE can skip a subquery. Each execution
takes a fresh snapshot before the first proposed row. Even a multi-row
ON CONFLICT command reads the original table through that snapshot.

INSERT shares subquery binding and planning with UPDATE and DELETE.
The extended protocol replans INSERT statements containing subqueries
at Bind so a changed source column must still fit the target. This adds
planning work on repeated Bind calls. Ordinary VALUES writes skip the
snapshot and this extra planning.

## Reproduction

Run from the repository root in the Nix shell with the pinned reference
build available. The final command reuses the focused pg_regress script
from [milestone 647](../evidence/milestones/647-insert-integration.json).

```sh
cargo build --bin squeal
python3 tests/insert_subquery.py
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
for t in extended_wire named_wire insert_arity conflict_alias conflict_batch row_mutations delete_rows login_queries schema_roles temp_tables; do
    python3 "tests/$t.py" || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/647-insert-integration.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
```

All 39 observations matched PostgreSQL 18.7, including a VALUES-derived
source, multiple rows and columns, RETURNING, rollback, restart, local
and schema-qualified tables, parameter changes and source DDL. A separate
native test verified that a switched role cannot read another role's
temporary table through an INSERT subquery. Both wire suites passed
(23 extended and 18 named tests), as did the adjacent focused suites.
The unit run passed 512 Rust and 26 Python tests with six Rust tests
ignored. Lint and 2,108 SQL differential comparisons passed.

The focused debug run passed test_setup. Both insert and insert_conflict
still failed. Counting added and removed lines after the two diff headers
with `diff -U0`, insert fell from 902 to 887 and insert_conflict stayed
at 521. The first remaining insert difference is SET STORAGE PLAIN.
This measurement adds no upstream pass. The latest full release
schedule remains [milestone 647](COMPATIBILITY-REPORTING.md).

## Limits

This slice covers uncorrelated scalar SELECTs in VALUES. EXISTS and
correlated ARRAY probes, prepared ON CONFLICT, mixed temporary and
persistent write sources, and combining sequence defaults with scalar
subqueries remain outside the supported scope.
