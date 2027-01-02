# Binary COPY file import

Read complete files through the existing directory handles. Validate signature, flags, extension boundaries, tuple widths, field lengths and trailer before inserting. Supported fields decode to values for the existing COPY conversion and constraint path. Invalid framing blocks all inserts. The file boundary check for text sent as binary now expects SQLSTATE 22P04.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in copy_binary_import copy_binary_export copy_directory copy_data_scratch temporary_set_queries
do
    python3 tests/$f.py || exit 1
done
cargo test copy_input
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 20 binary import comparisons matched. The five suites, four input unit tests, lint and test_setup passed. The unchanged misc replay matched the binary COPY round trip for inherited rows.

## Limits

Only file input without extra options qualifies. The decoder accepts booleans, integers, floats, UTF8 text, varchar, name, points and nulls. It requires an explicit trailer and retains existing byte and row limits. Composite functions still differ in misc.
