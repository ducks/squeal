# Reverse name export

Validate the regression module export against its exact signature. Reverse name bytes in Rust, preserving strict null behavior, PostgreSQL name input truncation and caller-defined aliases.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in reverse_name regress_module binary_cast_catalog raw_text wide_characters operator_exists
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 9 direct comparisons and six related suites matched PostgreSQL. Lint and test_setup passed. The unchanged misc replay reached the UPDATE FROM pair limit and remains failing.

## Limits

Malformed UTF-8 output is rejected. The misc script still needs composite function arguments, selective UPDATE FROM joins, COPY and temporary LIKE support.
