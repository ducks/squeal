# Dynamic statements and RAISE INFO

Anonymous record blocks retain the requested INFO, WARNING or NOTICE
severity when interpolating a result from EXECUTE. This covers the
supported simple formats, leaving other levels and formats unsupported.

Run inside nix-shell at the repository root with the pinned reference built.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt && cargo build --bin squeal && python3 tests/dynamic_select.py && make lint
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/673-upstream-catalog.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_operator"))')
bash -c "$focused_script" bash target/debug/squeal
```

Lint passed. All 26 dynamic observations matched PostgreSQL on each WAL
layout. Both unchanged scripts passed (pair-UoNAYE). Running create_operator
alone without test_setup gives four schema permission differences
(pair-SjVzk4). Only the full schedule determines its qualification.
