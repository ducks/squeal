# Convert plain text to phrase queries with explicit configurations

Support phraseto_tsquery with explicit English, simple and locally mapped configurations. Reuse measured gaps between positions to combine expression trees.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in phrase_conversion mapped_queries mapped_vectors configuration_mappings search_config synonym_lexemes thesaurus_lexemes dictionary_compounds hunspell_flags ispell_lexemes dictionary_lexize search_dictionary
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqtsdicts.sh
echo 'regress tsdicts' >> /tmp/sqtsdicts.sh
bash /tmp/sqtsdicts.sh target/debug/squeal
make lint
```

On the combined stack through 1055, 29 comparisons matched per WAL layout. All listed suites and lint passed. The unchanged standalone tsdicts replay passed at pair-5FN3wr with output identical to PostgreSQL.

## Limits

The one-argument default configuration overload is outside this slice.
