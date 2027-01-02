# SQL procedure table row types

Slice 719 allows procedure parameters to use row types from ordinary
public tables. Registration occurs in the staged CREATE, assigning a
separate type OID and copying the column descriptor. The type is visible
in pg_type and pg_class. CALL coerces each ROW field with the ordinary
composite binder. Recovery validates the descriptor and relation OID.
A dependent procedure prevents DROP TABLE until the procedure is dropped.

Only supported composite field types are available. This path does not
cover temporary relations, partition roots, materialized views, inheritance
children, standalone table row casts or array companions. Table rename and
descriptor rewrites of registered rows remain unsupported.

## Reproduction

Run in nix-shell with the PostgreSQL 18.7 pin.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
python3 tests/procedure_rows.py
for t in typed_tables procedure_arguments procedure_outputs procedures procedure_acls routine_discovery
do
    python3 tests/$t.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results

Run pair-EA386t passed both unchanged scripts with PostgreSQL 18.7
pg_regress. The focused pass does not qualify a full schedule.
Both append and preallocated WAL matched 15 new observations plus 168
checks for procedure arguments, outputs, calls, privileges and discovery.
The typed table comparison matched another 31 observations.
Lint passed.
