# Generated CHECK names

Slice 674 generates names for unnamed table checks in CREATE TABLE and
ALTER TABLE ADD CHECK. A single distinct referenced column contributes
its name, while constant and multi-column checks use the relation name
alone as their prefix. Naming respects the identifier byte limit and
adds numeric suffixes for collisions.

The cardinality function counts all array elements, including nulls.
It returns zero for empty arrays and NULL for a null input. The immutable
CHECK expression subset now accepts cardinality of a direct array
column. General user-defined functions and more complex function
expressions in checks remain outside this change.

## Verification

Inside nix-shell, with the pinned PostgreSQL installation and the
[focused runner](BRIN-INTEGERS.md) from slice 655, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/check_names.py
bash /tmp/brin655.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

All 26 differential observations matched under each WAL layout,
including violations after a restart. Lint passed and 504 server tests
passed with six ignored. Unchanged focused run pair-eNKA7N passed
test_setup. The three BRIN regressions now accept their unnamed checks
and still fail with 97, 10 and 164 changed lines respectively in brin,
brin_bloom and brin_multi. Remaining differences include procedural
loops and heap placement for updates. This branch builds on slice 668
and predates the separate record and RETURNING loop changes.
