# PostgreSQL trigram contract

The pinned PostgreSQL 18.7 reference installs pg_trgm 1.6. The unchanged Discourse
dump first stops at its CREATE EXTENSION statement on line 47; it contains no
gin_trgm_ops or gist_trgm_ops index definitions. This does not make installation
a harmless no-op: Discourse's similar-topic queries call similarity on titles
and post bodies.

The reference probe records 239 real SQL observations. These are PostgreSQL-only
results and award no Squeal or upstream-regression compatibility credit.

## Extraction and comparison

Words are alphanumeric runs, lowercased and padded with two leading spaces and
one trailing space. Extraction sorts and deduplicates three-character windows.
Repeated words therefore do not increase ordinary similarity. Punctuation,
underscores and whitespace separate words.

The reference database uses UTF-8 with libc C locale. In this configuration,
non-ASCII characters separate words: café yields the trigrams for caf, while 猫
yields none. Rust's Unicode is_alphanumeric or to_lowercase would not reproduce
that contract. Other PostgreSQL locales can recognize multibyte letters, compact
their trigrams with legacy CRC32, and change case conversion. C-locale support
must not be advertised as arbitrary collation support.

similarity returns real (float4), using intersection count divided by union
count. An empty set on either side gives zero, including two empty inputs.
The distance operator returns one minus similarity, also in float4. Strict
functions propagate SQL NULL. show_trgm returns text[].

word_similarity searches a continuous extent of the second input's ordered
trigrams. strict_word_similarity additionally restricts extents to word
boundaries. They are directional; swapping operands requires their commutator
operators. The probe records both forms and their distance identities across
eight targeted and eighty deterministically generated pairs.

## Settings and catalog lifecycle

The three thresholds default to 0.3, 0.6 and 0.5. Similarity operators use an
inclusive comparison. At threshold zero even disjoint and empty sets match;
at one only maximal similarity matches. Thresholds outside [0,1] fail with
22023. SET LOCAL rolls back; RESET restores the default. These are actual
session settings, not immutable function constants.

Installation rolls back, duplicate installation fails, and IF NOT EXISTS emits
a notice. Extension descriptions are catalog metadata. Unqualified functions
disappear from lookup under an empty search_path; public-qualified calls work.
Real GIN/GiST indexes depend on the extension, prevent ordinary DROP EXTENSION,
and participate in transactional DROP CASCADE. Reference indexed-query checks
do not prove index-plan selection or performance.

## Native implementation sequence

1. Bounded C-locale extraction and float4 similarity/distance, compared with
   these reference observations. Include NULL and binary type behavior during
   SQL integration.
2. Actual durable extension/function identities, transactional installation and
   comments, search-path lookup, and working SQL calls. Unsupported APIs must
   fail explicitly rather than appear installed and executable.
3. Threshold settings, operators and directional word-similarity semantics.
   GIN/GiST access methods and arbitrary collations remain separate explicit
   gaps until implemented and qualified.

Strict unchanged restore must be retried after native integration. Neither this
contract nor a native scalar function establishes full restore or Discourse boot.

```sh
nix-shell --run 'make -C .cache/reference/build/contrib/pg_trgm -j2 && make -C .cache/reference/build/contrib/pg_trgm install'
nix-shell --run 'python3 tests/pg_trgm_reference.py'
```
