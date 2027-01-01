# NEW field assignments in BEFORE INSERT triggers

A PL/pgSQL trigger body can assign scalar expressions to NEW fields with
either assignment spelling. Each executed assignment binds against the
current row, coerces to the target type and updates that field. Later
statements and subsequent triggers see the changes. RETURN NULL suppresses
the row. BEFORE INSERT runs before generation and constraint checks.

A routed row stays on its selected leaf. If a trigger moves the row outside
that leaf, the write fails atomically and reports the changed tuple using
the original insert target layout.

## Verification

Use the PostgreSQL 18.7 cache and the local 20261202 Discourse capture in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in trigger_assignment trigger_writes function_trigger_reference partition_checks dropped_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range trigger_body
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

The 42 observations matched on each WAL layout and 21 related suites
passed, including 180 reference invocations of trigger programs. The unit
test that previously rejected all NEW assignments now verifies a returned
changed value and rejects unsupported expressions. Lint and 513 Rust and
26 Python tests passed with six Rust tests ignored. Unchanged test_setup
passed. insert still fails with 198 changed lines, down from 215, first
at a fixed-width character LIST. insert_conflict still fails with 521.

## Limits

The assignment subset accepts the scalar expressions used by trigger
conditions. Updates, statement and AFTER triggers cannot use these
assignments. Routed leaf triggers with RETURNING remain unsupported.
