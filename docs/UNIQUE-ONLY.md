# Unique indexes on ONLY partition parents

ONLY creates a unique index on the named relation. An incomplete partition
index tree cannot arbitrate ON CONFLICT, even if matching columns have a
separate leaf index. Explicit attachments make a completed tree eligible.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in unique_only
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 19 observations matched on each WAL layout and lint passed. The
unchanged focused run passed test_setup and insert. insert_conflict fell
from 421 to 418 differing lines.

## Limits

For parents with existing partitions, use ONLY and explicit child index
attachments. Recursive unique index creation remains unsupported.
