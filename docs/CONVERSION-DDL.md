# Character conversion DDL

Slice 680 adds conversion names to the persistent namespace catalog.
The live pg_conversion snapshot combines the pinned descriptors with
user objects. CREATE checks both encoding IDs and the conversion
procedure's registered encoding pairs, rejecting SQL_ASCII, missing
functions, duplicate names and conflicting defaults. Every supported
default maps to the same procedure as the built-in conversion for that
pair. Existing conversion execution retains its byte and encoding limits.

The namespace allocator supplies stable OIDs. Recovery validates those
IDs, the namespace, names, default uniqueness and procedure links.
Dropping a schema restricts or cascades through its conversions.

## Reproduction

Run in nix-shell with the pinned PostgreSQL 18.7 reference and core kit.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/conversion_ddl.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
for f in conversion_catalog conditional_drop catalog_links catalog_oid_indexes
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Results and limits

All 28 observations matched PostgreSQL on both WAL layouts, including
invalid inputs, rollback, restart, catalog projection and schema cascade.
All four related suites and lint passed. The unit suite passed 515 Rust
and 26 Python tests, with six Rust tests ignored. The focused run passed test_setup
and matched the conversion section of drop_if_exists. That file still
differs on text search and procedures on this branch base.

DDL is limited to the bootstrap administrator, up to 128 custom names
and encoding pairs supported by the pinned conversion catalog. Built-in
conversion removal, arbitrary conversion functions, ownership changes
and additional encoding aliases remain unsupported.
