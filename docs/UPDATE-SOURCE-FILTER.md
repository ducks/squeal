# UPDATE FROM source equalities

A leading equality on the source alone can reduce the input to UPDATE FROM before applying the row pair limit. Eligible expressions compare an integer, text or name source column with a non-null literal of the same type. The executor retains source order and rechecks the entire predicate against candidate pairs.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in update_source_filter update reverse_name copy_data_scratch
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 14 comparisons matched per WAL layout. Four suites, lint and test_setup passed. The unchanged misc replay reached COPY without the UPDATE FROM row pair error.

## Limits

The existing pair limit still applies to retained rows. Other types, computed expressions and non-leading filters do not get this optimization. The unchanged misc replay still differs on row functions, temporary set queries and binary COPY.
