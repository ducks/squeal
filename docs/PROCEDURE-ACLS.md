# Procedure EXECUTE privileges

Slice 718 keeps EXECUTE grants with the routine identity. Every CALL
checks the invoker, including nested calls. A switched role can only call
public procedures with literal arguments and insert fully specified
literal rows into accessible tables. Procedures with output parameters
and tables with triggers, rules or checks remain outside this restricted
path. Each INSERT checks the invoker's table rights before changing the
staged catalog.

## Reproduction

Use nix-shell with pinned PostgreSQL 18.7.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/procedure_acls.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

## Evidence

Append and preallocated WAL each matched 40 PostgreSQL observations.
These include nested calls and rollback of a staged write when the
second procedure lacks EXECUTE. Run pair-qA8I5p passed test_setup.
The only remaining create_procedure difference involves the int8_tbl
row type.
Lint passed.
