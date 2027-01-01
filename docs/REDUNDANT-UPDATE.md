# Suppression of redundant updates

A BEFORE UPDATE row trigger bound to the PostgreSQL built-in
suppress_redundant_updates_trigger compares the original row with
the proposed row at its position in trigger name order. Equal rows
stop further processing and contribute nothing to RETURNING or the
command count. The stored trigger records the pinned pg_proc identity
1291. Recovery validates the event and column types before use.

## Verification

Run in nix-shell with PostgreSQL 18.7 pinned in upstream.toml.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make lint
cargo build --bin squeal
python3 tests/redundant_update.py
python3 tests/catalog_drops.py
python3 tests/row_trigger_events.py
python3 tests/trigger_writes.py
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "drop_if_exists"))')
bash -c "$focused_script" bash target/debug/squeal
```

Lint passed. Both WAL layouts matched 22 trigger comparisons each. The related suites passed 20 catalog
drop checks, 21 row event checks and 56 trigger write checks. The unchanged
drop_if_exists still fails with 109 changed lines, down from 111.

## Limits

The trigger supports before-update events on integers, booleans, text,
varchar, bytea, UUID and date. It compares the stored Squeal values.
It cannot reproduce byte-level differences from external or compressed
PostgreSQL tuple storage. Other event combinations and representations
are rejected when creating the trigger.
