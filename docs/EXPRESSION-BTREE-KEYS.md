# Ordinary expression keys

Slice 011b105 adds parenthesized boolean expressions and JSONB field
extraction to ordinary btree keys. Four notification indexes extract
text fields from a varchar column cast to JSONB and exclude NULLs.
Two menu orderings combine booleans and scalar-array comparisons.

The parser keeps expression SQL in key order. Slot numbers after the
physical table columns identify the expression outputs. Binding runs
even on an empty table. The predicate and key paths share a bounded
immutable subset. JSONB extraction accepts a direct JSONB column or
a direct text, varchar or JSONB column cast to JSONB, with a literal
field name. Each expression has an 8,192-byte limit.

The executor filters rows before projecting keys. An excluded row therefore
need not contain valid JSON when only the key uses the cast. One index at
a time, the executor evaluates matching keys within a 32 MiB projection
budget. It sorts existing and staged positions together before publishing
any rows. The index retains SQL, positions and optional INCLUDE values.
Recovery rebinds expressions and checks the slot sequence, membership,
order and payloads. Re-evaluating existing rows costs a scan per write.
Planner index scans and arbitrary expression functions remain open.

## Reproduce

Run inside the project Nix shell.

```sh
make lint test test-unique-indexes
python3 tests/jsonb_field_text.py
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261226-expression-btree-keys/strict --timeout 1800
```

Lint, 395 Rust tests and 22 Python tests passed, with six Rust tests
ignored. JSONB extraction matched 44 SQL cases and ten prepared
conversations. The existing constant-cast timing difference remains.
Five indexes matched PostgreSQL order and payloads before and after
restart on both WAL layouts. The recovery suite rejected 40 checksummed
corruptions and accepted four controls.

Strict replay created 578 of 904 explicit indexes and stopped on the
left function at line 36062 with SQLSTATE 42601. The psql exit was 3
without a timeout. The upstream regression schedule was not rerun.
