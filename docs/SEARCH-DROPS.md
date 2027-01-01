# Text search object resolution

DROP TEXT SEARCH looks up parser, template, configuration and dictionary
names in the pinned catalog tables. Missing schemas and absent targets
produce separate diagnostics. Removal of installed objects fails explicitly.
User-defined configurations and dictionaries still need creation support.

Lint passed and 16 search checks and 20 catalog checks matched PostgreSQL.
The unchanged drop_if_exists still fails with 53 changed lines.

## Verification

Run in nix-shell with PostgreSQL 18.7 pinned in upstream.toml.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make lint
cargo build --bin squeal
python3 tests/search_drops.py
python3 tests/catalog_drops.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
```
