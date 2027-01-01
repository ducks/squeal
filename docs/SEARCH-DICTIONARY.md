# Registering text search dictionaries

The server stores a distinct identifier, template identity and ordered options
for each public dictionary. Creation checks template membership and the
installed resource list. Catalog rows, rollback, restart and removal follow
the current transaction. The registry holds up to 256 dictionaries.

Simple dictionaries can use the installed English stop words. Ispell
registration accepts the bundled PostgreSQL 18.7 dictionary and affix
resources under the adjacent COPYRIGHT. The test checks the files against
the pinned source. The server never opens client-supplied paths.
Dictionary execution through ts_lexize, arbitrary files and configuration
mapping changes remain unsupported.

Lint passed. Both WAL layouts matched 22 dictionary and 25 configuration observations
each. All 16 conditional search drop observations matched. The focused
drop_if_exists still failed with 45 changed lines in conversion and procedure
handling on this branch.

## Verification

Run in nix-shell with PostgreSQL 18.7 pinned in upstream.toml.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make lint
cargo build --bin squeal
python3 tests/search_dictionary.py
python3 tests/search_config.py
python3 tests/search_drops.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
```
