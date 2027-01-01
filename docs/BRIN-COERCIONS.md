# BRIN Bloom equality through implicit casts

Slice 699 enables Bloom lookups on CIDR columns promoted to inet and
fixed-width character columns promoted to bpchar. The former preserves
the network address and mask, and the latter uses the same trailing
space rule as the index hash. Other expressions still require a scan.
The heap always rechecks the complete comparison.

The 29 operator rows in the upstream Bloom regression now run through
the anonymous block. The block constructs each condition, inspects
EXPLAIN under two planner settings, and compares TID collections and
result counts. The ordinary binder, planner and executor perform those
queries.

## Verification

Inside nix-shell with the pinned PostgreSQL installation, use the
[focused runner](BRIN-INTEGERS.md) from slice 655 with the following
test lists.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_filters.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup brin_bloom/' /tmp/brin655.sh >/tmp/bloom699.sh
bash /tmp/bloom699.sh target/debug/squeal
sed 's/test_setup brin brin_bloom brin_multi/test_setup create_index brin_bloom/' /tmp/brin655.sh >/tmp/brin663.sh
bash /tmp/brin663.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
make test-brin
python3 tests/dynamic_select.py
```

All 83 Bloom observations matched PostgreSQL for each WAL layout,
including the exact cost-free aggregate plans and TID arrays. Focused
pair-cn6T27 had one difference in brin_bloom. The test requests a
non-BRIN index error for tenk1_unique1, which is created by the
unchanged create_index.sql on line 24. Running test_setup alone omits
that index.

Lint, the BRIN suite and both sets of 24 dynamic SELECT comparisons
passed. The server suite passed 505 tests with six ignored and one
failure. The unrelated prepared statement snapshot budget test also
failed on the independent slice 710, and is tracked in slice 715.

With the real prerequisite, pair-4Le06F passed test_setup and
brin_bloom. The output of brin_bloom was byte-identical to the pinned
expected file. The prerequisite create_index still failed elsewhere.
This focused run does not establish a new full-schedule count.

## Limits

Bloom pruning supports equality and nullness. Other operators and
other class families need separate implementations. Cost estimates for
heap aggregates remain approximate.
