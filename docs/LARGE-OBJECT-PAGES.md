# Transactional large objects

Store bytes in bounded 2048-byte pages using Arc snapshots. Each successful statement publishes its registry with the catalog. Exercise explicit and allocated OIDs, bytea data, duplicate errors, INSERT sources, unlink, rollback, and recovery.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in large_object_pages
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqlo.sh
echo 'regress test_setup largeobject' >> /tmp/sqlo.sh
bash /tmp/sqlo.sh target/debug/squeal
make lint
```

All 22 comparisons matched per WAL layout. Lint and test_setup passed. The unchanged largeobject script still differs starting at ALTER LARGE OBJECT.

## Limits

Access is restricted to each object's owner and bootstrap users. Descriptor operations, metadata DDL, read-only transactions, and import and export are separate slices. Existing table-size budgets and the new 8 MiB object-storage budget bound data volume.
