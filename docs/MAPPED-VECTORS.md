# Apply configured dictionaries when building document vectors

Identify parser token classes. Apply ordered dictionaries, retain alternate stems at the same position, and give sequential positions to thesaurus replacements.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in mapped_vectors configuration_mappings search_config synonym_lexemes thesaurus_lexemes dictionary_compounds hunspell_flags ispell_lexemes dictionary_lexize search_dictionary
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqtsdicts.sh
echo 'regress tsdicts' >> /tmp/sqtsdicts.sh
bash /tmp/sqtsdicts.sh target/debug/squeal
make lint
```

On the combined stack through 1053, 29 comparisons matched per WAL layout. All listed suites and lint passed. The unchanged tsdicts replay differs only on query expressions.

## Limits

Mapped query expressions are separate work. Existing scanner restrictions still apply.
