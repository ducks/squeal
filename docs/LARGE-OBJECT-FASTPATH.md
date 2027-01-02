# Binary large object function calls

Decode bounded FunctionCall frames, construct typed expressions and reuse SQL large object execution. Test fastpath descriptor operations and real psql client-side file import, export and unlink.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in large_object_fastpath function_call large_object_metadata large_object_descriptors large_object_pages large_object_fragments
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqlo.sh
echo 'regress test_setup largeobject' >> /tmp/sqlo.sh
bash /tmp/sqlo.sh target/debug/squeal
make lint
```

Lint, 20 fastpath observations per WAL layout, psql round trips and all five related suites passed. Unchanged test_setup passed. The first remaining largeobject difference is the anonymous block.

## Limits

Only binary libpq large object operations are supported. Server-side import, export, read-only handling and anonymous blocks remain separate.
