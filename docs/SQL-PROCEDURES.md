# SQL procedure bodies

Slice 687 supports quoted LANGUAGE SQL procedure bodies with inputs.
INSERT VALUES, scalar SELECT and nested CALL statements run against
one staged catalog in statement order. A later error discards the
preceding writes. CALL evaluates each input once and binds its typed
value by name or position in body expressions. It uses the function
overload resolver for input type inference, including polymorphic types.
The procedure runner uses an explicit statement stack. A single call
can expand up to 256 statements and copy up to 16 MiB of argument data.

SQL procedure definitions reject invalid attributes, out-of-range
positional parameters and unsupported statements. Routine recovery
reparses the same body. Relation and named parameter binding happen
when called. Non-bootstrap roles cannot run these SQL procedures.

## Reproduction

Run in nix-shell using the PostgreSQL 18.7 reference and regression kit.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/sql_procedures.py
python3 tests/procedures.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_procedure"))')
bash -c "$focused_script" bash target/debug/squeal
for f in routine_languages routine_inserts routine_integration routine_ddl
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and gaps

In each WAL layout all 35 SQL procedure observations and 41 PL/pgSQL
procedure observations matched PostgreSQL. The four related suites and
lint passed. The unit suite passed 516 Rust and 26 Python tests with six
Rust tests ignored. The regression run passed test_setup.

The isolated create_procedure file still differs on routine discovery,
SQL-standard bodies, named and default inputs, OUT and INOUT parameters,
routine alteration and privileges. Body-level transaction control, DDL,
table-valued queries and RETURNING clauses remain unsupported.
