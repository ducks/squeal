# Procedure and function discovery

Slice 688 implements pg_get_function_result and pg_get_functiondef for
supported user declarations. The argument display and pg_proc arrays
share one declaration-order representation of IN, OUT, INOUT and
VARIADIC arguments. Procedure results are SQL NULL. The declaration
renderer quotes identifiers, preserves source bytes and chooses a
dollar quote delimiter that avoids the body.

## Reproduction

Run in nix-shell using PostgreSQL 18.7. The second build includes
descriptions generated from the new procedure inventory.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/catalog_descriptions.py --write
cargo build --bin squeal
for f in routine_discovery catalog_descriptions routine_languages sql_procedures procedures routine_integration
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and gaps

The 15 description observations matched PostgreSQL on both WAL layouts.
Lint and five related suites passed, including 1,953 catalog descriptions.
In the focused unchanged regression test_setup passed. The initial
function and procedure listings, definitions and calls match through
the first quoted SQL procedure. The create_procedure file still differs
on SQL-standard bodies, output parameters, named and default inputs,
privileges and alteration.

Definition rendering excludes built-in, C, internal, RETURN-expression
and set-returning functions. Result metadata coverage for built-ins is
limited to the registered scalar and aggregate signatures.
