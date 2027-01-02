# Procedure argument forms

Slice 690 adds named CALL arguments, trailing integer input defaults
and variadic SQL procedures. The parser retains argument names on each
call, including nested calls. Resolution places expressions in declaration
order, fills omitted trailing defaults and rejects duplicate assignments.
Output-only expressions still participate in type checks without being
evaluated. Variadic inputs use the existing array packing implementation.

The routine descriptor stores default constants. The pg_proc snapshot
exposes their count and SQL text. pg_get_function_arguments and
pg_get_functiondef include defaults and parameter modes.

## Reproduction

Run in nix-shell with PostgreSQL 18.7 reference and regression tools.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/procedure_arguments.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
for t in procedures sql_procedures procedure_outputs routine_discovery routine_languages routine_integration variadic_routines
do
    python3 tests/$t.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and limits

Lint, seven related suites and 32 observations per WAL layout passed.
The unchanged focused
run passed test_setup. The create_procedure file still differs in
SQL-standard bodies, composite row types, privileges and routine changes.
The named and variadic argument sections match.

Defaults are signed integer constants on integer inputs. Default
expressions, explicit VARIADIC array notation and the complete PostgreSQL
preference rules for competing implicit casts remain unsupported.
