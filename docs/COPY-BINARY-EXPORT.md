# Binary COPY file export

Direct table exports recognize the legacy BINARY prefix and the FORMAT binary option. A bounded scratch file gets the PostgreSQL signature, zero flags and extension length, typed rows and a trailer. Nulls use length -1. Column lists retain caller order and points store two network-order doubles.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in copy_binary_export copy_data_scratch temporary_set_queries
do
    python3 tests/$f.py || exit 1
done
cargo test copy_export
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 8 observations including three byte-for-byte file comparisons matched PostgreSQL. Three suites, three export unit tests, lint and test_setup passed. The unchanged misc replay reached the binary import after a successful binary export.

## Limits

Only table exports to approved files qualify. Streaming, extra options, query exports and non-null types outside integers, booleans, floats, text, varchar, name and point remain unsupported. The unchanged misc script still needs binary input and composite functions.
