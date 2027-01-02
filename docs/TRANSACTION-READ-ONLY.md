# Transaction access modes

Retain the requested access mode alongside isolation for the explicit transaction. Check object functions, writes, COPY FROM and sequence mutations. Compare rollback to a savepoint, read-only descriptors, guarded DML and mode reset on commit.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in transaction_read_only large_object_fastpath function_call large_object_metadata large_object_descriptors large_object_pages large_object_fragments
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqlo.sh
echo 'regress test_setup largeobject' >> /tmp/sqlo.sh
bash /tmp/sqlo.sh target/debug/squeal
make lint
```

All 94 comparisons matched per WAL layout. Lint, related suites and test_setup passed. Unchanged largeobject output still differs at anonymous blocks and server file operations.

## Limits

This slice implements explicit transaction modes only. Anonymous blocks, procedure calls and some maintenance commands are conservatively rejected in read-only mode. SET TRANSACTION and default_transaction_read_only remain unsupported.
