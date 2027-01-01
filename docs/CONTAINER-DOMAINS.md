# Domains over arrays and composite types

Slice 653 adds CHECK predicates on integer arrays and named composite
types. Squeal resolves field positions against the base type when a
domain is created. The catalog persists those positions, subscripts and
typed tests. Recovery verifies that predicates still apply to the base
descriptor and checks the stored values.

A subscript uses the stored lower bound. Missing elements and missing
fields yield SQL NULL. A comparison with NULL passes CHECK, while
IS NOT NULL rejects the same value. INSERT evaluates a domain over
the completed column after combining assignments. In an array of
domains, each individual element replacement must satisfy the element
domain. The PostgreSQL comparison exercises both cases.

A domain over a named composite uses the record layout in pg_type.
Its array has double alignment. Dropping the composite tracks dependent
domains and reports the cascade when the domain is removed.

## Verification

Run in the Nix shell with PostgreSQL 18.7 built in `.cache/core-reference`.
The focused script comes from [milestone 649](../evidence/milestones/649-plain-heap.json).

```sh
cargo build --bin squeal
python3 tests/container_domains.py
for f in int_array_domains range_domains multirange_domains uuid_domain enum_domains domain_column_cascade scoped_domains domain_functions composite_arrays insert_paths insert_rules insert_arity insert_subquery
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
```

The 33 observations matched PostgreSQL under append and preallocated
WAL. They include non-unit array bounds, NULL comparisons, direct casts,
anonymous records from SELECT, multirow failure, pg_type and restart.
Separate native checks reject missing fields, OR and text comparisons
without registering a domain. Lint passed on both toolchains. The final
unit run passed 512 Rust and 26 Python tests, with six Rust tests ignored.
The broader SQL run matched 2,108 statements and all 205 storage
tests passed. Both suites started before the last refinement to anonymous records in INSERT SELECT.

In the unchanged focused run, test_setup passed. The insert output now
matches through the composite domain cascade notice. Counting added and
removed lines with diff -U0 excluding file headers, insert fell from 725
to 625 and insert_conflict stayed at 521. Both complete files still fail.
The first remaining difference is the range partition key containing
a text column and an integer expression. This run adds no full file to
the previous 126/235 baseline.

## Limits

The predicate compiler supports up to 32 tests joined by AND in one
CHECK. Tests can use IS NULL, IS NOT NULL or integer inequalities
against a signed 32-bit constant. A field may have one constant array
subscript. Other expressions are rejected. Composite types retain
Squeal's existing field restrictions. UPDATE subfield assignments and
general domain dependency cascades remain outside this slice.
