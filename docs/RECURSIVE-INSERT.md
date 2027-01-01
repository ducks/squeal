# Recursive INSERT rules

A same-table unconditional DO INSTEAD INSERT with a scalar VALUES row
binds expressions against NEW at creation. Rewriting an INSERT raises
42P17 before rows are written. Unsupported actions and complex expressions
remain outside this subset. The unchanged drop_if_exists still fails with
107 changed lines, down from 111. Procedures and text search remain gaps.

Lint passed. Both WAL layouts matched 22 recursive rule observations
and 38 INSERT rule observations each.

## Verification

Run in nix-shell with PostgreSQL 18.7 pinned in upstream.toml.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make lint
cargo build --bin squeal
python3 tests/recursive_insert.py
python3 tests/insert_rules.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
```
