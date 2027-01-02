# Temporary LIKE over public tables

Resolve public LIKE sources against the current transaction snapshot before creating a temporary table. Copy definitions, required columns and optionally checks. Preserve temporary name shadowing and transaction rollback.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in temporary_like table_like scoped_like copy_temp_roundtrip copy_temp reverse_name
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 34 comparisons matched per layout, including rollback and shadowing. Six related suites, lint and test_setup passed. The unchanged misc replay still differed.

## Limits

Explicitly rejects mixed local and permanent LIKE sources and options that need external dependencies. The unchanged misc script still needs binary COPY and composite function handling.
