# Guarded scalar calls in anonymous blocks

Bind local variables and assign scalar query results from SELECT INTO. Evaluate PERFORM for side effects, catch matching exception codes and propagate uncaught errors. Guard the large object execution frame against mutation.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in anonymous_file_errors large_object_files transaction_read_only large_object_fastpath function_call large_object_metadata large_object_descriptors large_object_pages large_object_fragments
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqlo.sh
echo 'regress test_setup largeobject' >> /tmp/sqlo.sh
bash /tmp/sqlo.sh target/debug/squeal
make lint
```

All 13 anonymous execution comparisons per WAL layout, eight related suites and lint passed. The unchanged test_setup and largeobject pair passed in Squeal run pair-J51VYS.

## Limits

The supported anonymous language remains bounded to the implemented local types, statement shapes and exception conditions. Server file writes remain external transaction effects.
