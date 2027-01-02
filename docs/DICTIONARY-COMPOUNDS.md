# Split dictionary compounds into eligible stem sequences

Combine positional masks across affixes, traverse eligible dictionary stems, and bound recursion and the number of alternate sequences. Flatten recognized alternatives for ts_lexize.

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

On the combined stack through 1051, 51 comparisons matched per WAL layout. All listed suites and lint passed. Unchanged tsdicts still differs from the first ALTER TEXT SEARCH CONFIGURATION onward.

## Limits

The installed spelling resources are ASCII only. Very long terms and unsupported compound rules remain outside this scope.
