# COPY scratch data files

Allow the .data extension alongside .csv for scratch files. Preserve the opt-in directory, single-component path, file ownership, device and inode checks, exclusive creation and size limits.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in copy_data_scratch copy_export copy_roundtrip copy_temp_roundtrip copy_temp temporary_like
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 10 scratch comparisons, access-control checks and six suites passed. Lint and test_setup passed. The unchanged misc replay copied onek into a temporary table and then failed on a mixed-catalog EXCEPT ALL.

## Limits

COPY still requires a configured scratch directory. Other extensions stay disabled. The misc replay needs mixed-catalog set queries, binary COPY and row-type functions.
