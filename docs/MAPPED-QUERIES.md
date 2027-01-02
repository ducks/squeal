# Compose weighted text search expressions from dictionary variants

Combine compound components with AND, alternate forms with OR and propagate prefix and weight flags. Preserve phrase distances through stop words.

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

On the combined stack through 1055, 20 comparisons matched per WAL layout. All listed suites and lint passed. The unchanged standalone tsdicts replay passed at pair-5FN3wr with output identical to PostgreSQL.

## Limits

Structured normalization beyond the existing conjunction and phrase grammar remains unsupported.
