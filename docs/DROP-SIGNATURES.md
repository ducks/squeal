# DROP signature resolution

Slice 665 checks conditional DROP argument types against the live type
registry. Missing type and schema notices are produced after checking
closing punctuation. Casts require both types and AS. Ambiguous names
and syntax errors remain errors. Operator definitions can bind the
PostgreSQL int8xor function identity to the integer XOR executor. The
operator catalog handles deletion of bigint signatures in addition to
the older comparison registry.

## Verification

Run in nix-shell with the pinned PostgreSQL 18.7 build.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt --check
cargo build --bin squeal
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
python3 tests/drop_signatures.py
python3 tests/conditional_drop.py
make lint
for f in drop_operator_errors operator_ddl operator_links create_operator operator_catalog
do
    python3 tests/$f.py || exit 1
done
```

All 18 operator signature and 49 conditional drop observations matched in
each WAL layout, including rollback and restart. All five related suites
passed, as did lint. The focused unchanged drop_if_exists diff on the
658 base fell from 223 to 185 changed lines excluding the headers.

## Limits

The file still fails. Remaining gaps include operator class and family
DDL, conversions, text search, triggers, rules and procedures. Unresolved
types in nonfinal function argument positions and preparing an unresolved
drop through the extended protocol are unsupported.
