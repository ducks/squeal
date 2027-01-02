# Resolve English thesaurus lexemes

Match the longest applicable rule, apply English stemming and support literal substitutions. Direct ts_lexize uses one token of input.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in synonym_lexemes thesaurus_lexemes dictionary_compounds hunspell_flags ispell_lexemes dictionary_lexize search_dictionary
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqtsdicts.sh
echo 'regress tsdicts' >> /tmp/sqtsdicts.sh
bash /tmp/sqtsdicts.sh target/debug/squeal
make lint
```

On the combined stack through 1051, 17 comparisons matched per WAL layout. All listed suites and lint passed. Unchanged tsdicts still differs from the first ALTER TEXT SEARCH CONFIGURATION onward.

## Limits

Only installed English thesaurus resources are supported. Mapped phrase evaluation is separate.
