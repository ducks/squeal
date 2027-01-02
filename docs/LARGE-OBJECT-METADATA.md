# Expose large object ownership and ACL metadata

Add owner transfers, PUBLIC SELECT changes and descriptions. Check owner dependencies before dropping roles and refresh metadata and page catalogs after writes.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in large_object_metadata large_object_descriptors large_object_pages large_object_fragments
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqlo.sh
echo 'regress test_setup largeobject' >> /tmp/sqlo.sh
bash /tmp/sqlo.sh target/debug/squeal
make lint
```

On the combined stack through 1250, 33 comparisons matched per WAL layout. All listed suites, lint and unchanged test_setup passed. The unchanged largeobject replay differs at client-side unlink, file operations, anonymous blocks and read-only transactions.

## Limits

Additional role-specific grants and more general owner transfers remain unsupported.
