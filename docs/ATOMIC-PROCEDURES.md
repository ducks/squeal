# SQL-standard procedure bodies

Slice 716 recognizes BEGIN ATOMIC in procedure declarations. The simple
query splitter keeps statement boundaries inside the block. The stored
body expands INSERT column names and qualifies procedure parameters.
The catalog binds public table OIDs at creation and checks the target
descriptor again on recovery. Dropping a referenced table is blocked
until the procedure is removed.

The canonical SQL body supplies the pg_get_functiondef output and the
prosqlbody text. prosrc is empty for these procedures. CALL executes
the validated statements through the existing SQL procedure runner.

## Reproduction

Run inside nix-shell with the pinned PostgreSQL 18.7 reference and
regression kit.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/atomic_procedures.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
for t in procedure_arguments procedure_outputs routine_discovery sql_procedures procedures
do
    python3 tests/$t.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and limits

Lint and five related suites passed. All 21 SQL-standard procedure
observations matched on each WAL layout. The unchanged diagnostic
passed test_setup and the SQL-standard sections of create_procedure.
The file still differs in table row types, permissions and ALTER ROUTINE.

Supported blocks are empty or contain single-row INSERT VALUES statements
over plain public tables. Values may reference named input parameters,
integer constants and text literals. Utility statements, output arguments,
other expressions and cascading table drops remain unsupported.
