# Simple dictionary normalization

The ts_lexize builtin resolves a dictionary against the active statement catalog. User-created simple dictionaries respect English stop words when configured. The built-in simple and English stem dictionaries share the existing tokenizer resources. Empty output is distinct from NULL.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in dictionary_lexize search_dictionary
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqtsdicts.sh
echo 'regress tsdicts' >> /tmp/sqtsdicts.sh
bash /tmp/sqtsdicts.sh target/debug/squeal
make lint
```

All 20 direct comparisons per WAL layout, 22 existing dictionary comparisons and lint passed. The standalone unchanged reference tsdicts replay passed in pair-reference-hadEmK.

## Limits

Configuration and dictionary names must be literal arguments. Additional dictionary templates and full locale-dependent case folding are outside this slice. The unchanged tsdicts script still differs on spelling and configuration support.
