# Weighted search vectors

Discourse builds one vector per field with `to_tsvector(config, text)`,
labels its positions with `setweight(vector, weight)` and joins the vectors
with `||`. The join offsets right-hand positions by the highest remaining
left-hand position. Interior stop words leave gaps. Trailing stop words
add no offset.

For example, the user fields `squeal_member` (A) and
`synthetic capture member` (B) with the simple configuration produce

```text
'capture':4B 'member':2A,5B 'squeal':1A 'synthetic':3B
```

The configuration must be a literal `simple` or `english`, optionally
qualified with `pg_catalog`. ASCII case folding follows the pinned C locale.
English alphabetic tokens use the PostgreSQL 18.7 stop list and the
English Snowball algorithm from rust-stemmers 1.2.0. The original stop
list and PostgreSQL license are in `src/server/sql/tsvector/`.
The test checks the list against the pinned PostgreSQL source.

Under the reference UTF-8 database with LC_CTYPE=C, non-ASCII characters
are word characters, including non-ASCII punctuation. For example,
`CAFÉ` becomes `cafÉ`. Hyphenated words emit the compound followed by
each part, with English stop words retaining their position gaps.
The scanner handles signed decimal numbers, digit-only versions, mentions,
hashtags and [ordinary hosts and email addresses](SEARCH-ADDRESSES.md).
It rejects paths, markup and unsupported dotted words. Other locales,
full URL parsing and exact stemming for every word remain open.
Input and rendered vectors are limited to 64 KiB, with up to 4096 distinct
lexemes. General regconfig values, custom dictionaries, query matching
and ranking functions are outside this slice.

## Validation

With the pinned PostgreSQL source and reference binaries available, run

```sh
cargo build --bin squeal
python3 tests/search_vector.py
python3 tests/search_addresses.py
make lint test
```

The differential suite compares 96 observations per WAL layout against
PostgreSQL 18.7. It checks simple and English vectors, weight assignment,
position limits, NULL handling, SQLSTATEs, parameter descriptions and the
four-field user and post expressions. It inserts both vectors into a table
with a GIN index, rolls back an update and reads the saved vectors after
restarting Squeal in each layout.
