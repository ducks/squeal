# Catalog relationships and record loops

Slice 656 reads the pinned PostgreSQL 18.7 generated system_fk_info.h
through tests/catalog_fk_metadata.py. The generated descriptors support
pg_get_catalog_foreign_keys() as a table function, with regclass identities,
text arrays and array and optional flags in declaration order. Catalog
heap scans expose a CTID derived from the Squeal snapshot layout.
The tuple locations can differ from PostgreSQL.

Anonymous blocks with declared records can loop over SELECT results or
EXECUTE a computed SELECT. The interpreter binds scalar expressions against
the active record fields and local variables. Nested integer ranges, IF,
assignment and formatted NOTICE and WARNING messages run under statement,
step, memory and timeout limits. The implementation uses normal query
execution for the generated SQL. The differential test includes an
anti-join with actual missing references to verify the warning path.

## Verification

Run these commands from the worktree in the Nix shell. Both reference
installations use the pin in upstream.toml.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
python3 tests/catalog_fk_metadata.py
cargo build --bin squeal
python3 tests/catalog_foreign_keys.py
make lint
RUST_MIN_STACK=8388608 make test
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup oidjoins"))')
bash -c "$focused_script" bash target/debug/squeal
```

Lint passed and 512 Rust tests and 26 Python tests passed, with six ignored.
All 14 differential observations matched PostgreSQL, including all 219
foreign key rows, column names and types, and warning filtering.
The focused upstream run passed test_setup. The unchanged oidjoins
script reaches the third relationship and stops because pg_language is
unavailable. There is no new whole-file pass.

## Limits

Record fields are visible inside the record loop. Integer loops in this
interpreter reject shadowed variables. Record queries do not substitute
local variables into static SQL. EXECUTE requires one SELECT, and the
existing temporary table restrictions apply. Availability of regclass
names does not imply support for every system table and column. Dynamic
errors lack PL/pgSQL context and can point into the outer DO statement.
