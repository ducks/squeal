# PL/pgSQL procedures with empty blocks

Slice 676 persists procedure kind in the routine registry. Older
signatures retain function semantics. Registry validation checks the
signature and parses the entire empty block on creation and recovery.
The catalog exposes prokind p, the void result, input metadata, source
and PL/pgSQL language OID. CALL uses the same overload selection and
conversion rules as a function invocation, then evaluates its inputs.
Scalar and FROM invocations of a procedure raise 42809.

An explicit DROP signature checks the object kind after lookup. When
the signature is omitted, DROP PROCEDURE considers procedures and DROP
ROUTINE considers procedures, functions and aggregates. IF EXISTS still
reports ambiguous names. All objects in a multiple-target DROP must
resolve successfully before it takes effect.

## Reproduction

Run in nix-shell with the PostgreSQL 18.7 reference and regression kit.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/procedures.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
for f in conditional_drop drop_signatures routine_ddl routine_languages routine_integration routine_storage drop_owned
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and gaps

All 41 differential observations matched PostgreSQL in each WAL layout.
The seven related suites and lint passed. The unit suite passed 515 Rust
and 26 Python tests, with six Rust tests ignored. In the unchanged diagnostic,
test_setup passed and the procedure section matched. On this branch base,
drop_if_exists still differs on conversions, text search, an update
trigger and an INSERT rule.

Only empty PL/pgSQL blocks with supported input types are accepted.
Procedure OUT, INOUT and variadic parameters, CALL with named arguments,
procedure CASCADE drops and nonempty bodies remain unsupported.
