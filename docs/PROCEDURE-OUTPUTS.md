# Procedure output parameters

Slice 689 separates CALL argument matching from the stored input
signature. OUT placeholders participate in overload selection and are
skipped during evaluation. INOUT expressions are evaluated as inputs.
The final scalar SELECT supplies the named result columns in declaration
order. The engine resolves polymorphic declarations using the same type
rules as SQL functions, including anyelement and anyarray outputs.

DROP PROCEDURE and DROP ROUTINE with unmarked types try input and
complete signatures. A match on distinct objects is ambiguous. Explicit
IN, INOUT or OUT markers select the input signature only.

## Reproduction

Run in nix-shell using the PostgreSQL 18.7 reference and regression kit.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/procedure_outputs.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
for f in procedures sql_procedures routine_discovery routine_languages routine_integration conditional_drop drop_signatures
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and limits

Lint and seven related suites passed. All 40 observations matched
PostgreSQL on both WAL layouts. The suite
checks field names and OIDs, values, command tags, rollback, restart,
overloaded drops and an unevaluated division by zero. In the focused
unchanged run test_setup passed and create_procedure still differed.
Remaining gaps include table row types, named and default inputs,
variadic procedures, SQL-standard bodies, ACLs and ALTER ROUTINE.

Nested output calls and result shapes other than a final scalar SELECT
are unsupported. Output type coercion is checked when the procedure runs.
