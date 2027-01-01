# Nested INSERT targets

Slice 651 handles assignments such as `batch[2].tags[1]` in INSERT.
Each supplied expression has a destination column and a typed path.
Values are coerced to the final field or element type. Partial targets
start from NULL and repeated assignments build on the same column
before constraints and RETURNING run. Extending an array preserves
its lower bound or moves it down and fills gaps with NULL.

Named composites can contain arrays of supported scalar fields.
Recovery validates stored arrays of composites against the registered
array type and each non-null record against its field descriptor.

## Verification

Run from the repository root in the Nix shell with PostgreSQL 18.7
built in `.cache/core-reference`. The focused script is byte-for-byte
the one recorded for [slice 649](../evidence/milestones/649-plain-heap.json).

```sh
cargo build --bin squeal
python3 tests/insert_paths.py
python3 tests/insert_arity.py
python3 tests/insert_subquery.py
python3 tests/composite_arrays.py
python3 tests/conflict_batch.py
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
```

All 25 observations matched PostgreSQL under both append and preallocated
WAL, including restart, prepared parameters, SELECT sources, sparse arrays,
repeated subscripts, error positions and rollback of a failed multirow
insert. Separate native checks rejected oversized gaps and multidimensional
targets and verified that neither inserted a row.

Lint passed on the default toolchain and Rust 1.86. Unit checks passed
with 512 Rust tests, six ignored, and 26 Python tests. The broader
checks passed with 2,108 differential statements and 205 storage tests.
The SQL and storage runs started before the final diagnostic refinements.
The final build passed the focused comparisons and unit checks above.

The unchanged test_setup passed. The insert output matches through the
16-row nested assignment result. Counting added and removed lines with
`diff -U0` and excluding file headers, insert dropped from 863 to 737
and insert_conflict stayed at 521. Both full files still fail. The first
remaining insert difference is a cross-table rule action followed by
rule display and array domain checks. This focused run adds no full-file
pass to the last 126/235 baseline.

## Limits

Each array step addresses a single one-dimensional element. Array slices,
multidimensional assignments and subqueries in targets with a separate
SELECT source plan are unsupported. The existing 10,000-element array
limit applies. This slice covers INSERT and leaves UPDATE paths unchanged.
