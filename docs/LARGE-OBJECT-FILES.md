# Bounded large object server files

Import from the pinned source directory and export to exclusively created scratch files. Reuse the configured directory handles and single-component checks. Test missing parents, denied paths, symlinks, read-only transactions and restarts.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in large_object_files transaction_read_only large_object_fastpath function_call large_object_metadata large_object_descriptors large_object_pages large_object_fragments
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqlo.sh
echo 'regress test_setup largeobject' >> /tmp/sqlo.sh
bash /tmp/sqlo.sh target/debug/squeal
make lint
```

All 12 file comparisons per WAL layout, related suites, lint and test_setup passed. Unchanged largeobject differs only at the anonymous exception block.

## Limits

Only bootstrap sessions can access configured server paths. Operations are synchronous, bounded to 8 MiB and file writes are external effects that survive transaction rollback. Client-side file commands use libpq separately.
