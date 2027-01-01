# Hash partition writes

Slice 659 routes integer and text keys with the same seeded hash combination
as `satisfies_hash_partition`. A NULL component contributes nothing, so a
completely NULL key falls in remainder zero. Partitions share one modulus.
Absent remainders raise a missing-partition error with the evaluated key.
Parent scans follow remainder order, and direct writes enforce the requested
leaf's bound. Non-deferred primary keys must include all partition columns.

The engine validates partition layouts and checks the hash of every stored
row after loading and validating the routine registry. Custom hash support is
limited to immutable scalar SQL expressions over the key, seed, constants,
integer arithmetic, text length, casts and COALESCE. Recovery cannot depend
on session state, nested calls or procedural code. Other hash support
procedures can be cataloged, but writes using them fail explicitly.

## Verification

Use the pinned PostgreSQL 18.7 cache in a shell started with
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in hash_routing deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
bash -c "${focused_script/test_setup insert insert_conflict/test_setup hash_part insert insert_conflict}" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 44 hash-routing observations matched PostgreSQL in both WAL layouts.
Tests cover multi-column keys, non-ASCII text, custom integer and text
support, partial coverage, multirow rollback, direct writes, inherited
primary keys and recovery. Native checks rejected a volatile support
procedure on insert and a checksum-valid checkpoint with a changed
remainder. All 11 related suites passed. Lint passed, as did
512 Rust tests (six ignored) and 26 Python tests.

In the unchanged upstream runs, test_setup and hash_part passed. The
insert diff fell from 481 to 470 added and removed lines, excluding
headers. Line 542 still fails on generate_series in VALUES. The
insert_conflict diff grew from 520 to 523 lines because a missing
partition now reports its key when evaluating the row.
Those statements follow unsupported range attachments and should
ultimately succeed. Both files remain failures.

Nested hash partitions, mixed moduli, hash expression keys and general
SQL support functions remain outside this slice.
