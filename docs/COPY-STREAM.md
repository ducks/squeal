# COPY input stream aliases

COPY FROM accepts both stream names. The input direction comes from FROM.
Both spellings use the existing streaming protocol, validation, partition
routing and BEFORE trigger execution.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in copy_stream trigger_writes trigger_assignment partition_privileges returning_whole returning_tableoid
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 18 COPY observations matched per WAL layout. Five related suites and
lint passed. The focused run passed test_setup. insert fell from eight to
five changed lines and insert_conflict still differs by 519 lines.

## Limits

This slice covers frontend COPY input. It leaves export grammar and file
access checks unchanged.
