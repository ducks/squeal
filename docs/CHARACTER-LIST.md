# Fixed-width character LIST partitions

The engine applies the key's character width to LIST bounds before checking
for duplicates or overlap. Padding is preserved in the catalog and diagnostics.
A scalar character value routes separately from NULL, including when every
character is a space. Recovery verifies stored widths.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in character_list trigger_assignment partition_checks dropped_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 29 observations matched each WAL layout. The 19 related suites and
lint passed. Unit tests passed 513 Rust and 26 Python cases with six Rust
tests ignored. Unchanged test_setup passed. insert still fails with 192
changed lines, down from 198. Its first remaining mismatch is an INSERT
inside a WITH clause. insert_conflict still fails with 521 changed lines.

## Limits

Character expressions and custom collations are outside this slice.
The existing limits on partition keys and metadata bytes apply.
