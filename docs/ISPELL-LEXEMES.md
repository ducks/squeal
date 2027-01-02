# Ispell lexical normalization

Compile the installed Ispell dictionary and affix rules into stem and prefix or suffix lookups. Compare normalized forms, absent words and restart behavior against PostgreSQL.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in ispell_lexemes dictionary_lexize search_dictionary
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqtsdicts.sh
echo 'regress tsdicts' >> /tmp/sqtsdicts.sh
bash /tmp/sqtsdicts.sh target/debug/squeal
make lint
```

All 35 comparisons per WAL layout, two related suites and lint passed. The unchanged tsdicts script still differs on compounds and other dictionaries.

## Limits

Compound splitting and Hunspell flags remain separate work.
