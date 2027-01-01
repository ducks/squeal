# Resolving catalog objects for DROP

The executor checks access methods against the pinned method inventory.
Operator classes and families use the same rows as pg_opclass and
pg_opfamily, including user hash classes. USING must resolve to a known
method even when the operator object itself is optional. Qualified
collations and domains report a missing namespace before an object name.
Global language names follow the built-in language set. Extension checks
include installed extensions and the default PL/pgSQL installation.

## Checks

Run in nix-shell against the pinned PostgreSQL 18.7 installation.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt --check
cargo build --bin squeal
python3 tests/catalog_drops.py
python3 tests/drop_signatures.py
python3 tests/conditional_drop.py
make lint
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
```

Lint passed. The 20 missing-object comparisons matched the reference. Five native
checks confirmed explicit rejection of installed objects. The 18
signature and 49 conditional deletion comparisons matched under each
WAL layout. The unchanged drop_if_exists diff fell from 181 to 111
changed lines excluding file headers. The file still fails.

## Limits

Removal of installed access methods, operator classes and families,
languages and extensions remains unsupported. The engine rejects those
requests before mutation. Conversion, text search, procedure, trigger
and rule support remain incomplete.
