# Routine identity and attributes

Slice 717 resolves ALTER PROCEDURE, ALTER FUNCTION and ALTER ROUTINE
using their declared input types. It rejects missing signatures,
incorrect routine kinds and duplicate target signatures before changing
the registry. A successful rename preserves the OID. SQL functions can
also set STRICT and change volatility. Procedure declarations reject
function-only attributes.

## Reproduction

Run inside nix-shell with PostgreSQL 18.7 reference and regression tools.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/alter_routine.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
for t in procedures routine_discovery atomic_procedures procedure_outputs
do
    python3 tests/$t.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and limits

Omitting a signature requires a unique routine name for the selected kind. Renaming SQL-standard
procedures with bound INSERT targets and changing attributes on non-SQL
functions remain unsupported. Aggregate changes still use ALTER AGGREGATE.

Both WAL layouts matched PostgreSQL across 28 routine alterations,
41 procedure checks, 15 discovery checks, 21 SQL-standard procedure checks
and 40 procedure output checks. Focused run pair-btnom7 passed test_setup.
The unchanged create_procedure now differs only for table composite
arguments and invocation privileges.
Lint passed.
