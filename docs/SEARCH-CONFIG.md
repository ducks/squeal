# Copying text search configurations

Each configuration copy in public retains its own identity and a stable
reference to the original built-in mappings. Dropping an intermediate copy
does not affect a later one. Queries can select the mapping rows and use
the copy in to_tsvector and to_tsquery. Only English and simple configurations
are supported, with the existing tokenizer limits. ALTER and shadowing
built-in configurations are unsupported. The registry holds up to 256 copies.

Lint passed. Both WAL layouts matched 25 observations each including restart.
All 16 search drop observations matched. The unchanged drop_if_exists still
fails with 49 changed lines on this branch.

## Verification

Run in nix-shell with PostgreSQL 18.7 pinned in upstream.toml.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make lint
cargo build --bin squeal
python3 tests/search_config.py
python3 tests/search_drops.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
```
