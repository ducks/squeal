# Native trigram primitives

The Rust implementation extracts canonical C-locale trigram sets and computes
ordinary similarity and distance. It is qualified independently and compiled
only in tests until catalog-backed SQL integration is implemented. It does not
yet enable CREATE EXTENSION pg_trgm or advance the unchanged dump restore.

Extraction splits on non-ASCII-alphanumeric bytes, folds ASCII case, pads each
word with two leading spaces and one trailing space, and sorts/deduplicates
three-byte windows. These rules match the pinned PostgreSQL libc C locale;
they are not general Unicode word classification or arbitrary collation support.

Similarity merges the sorted sets to count their intersection, then divides
by their union using f32. An empty input set on either side gives zero.
Distance subtracts that f32 result from one. No f64 intermediate changes the
rounding. SQL NULL propagation and result type/encoding remain integration work.

Inputs are limited to 1 MiB of UTF-8 bytes each. Oversized inputs fail with
54000 and embedded NUL fails with 22021. Extraction creates at most input byte
length plus one three-byte entries, then sorts in place. A similarity call
retains at most two such buffers. No unbounded cache is introduced.

## Qualification

```sh
nix-shell --run 'make test-trigram-primitives'
nix-shell --run 'make lint test'
```

The first target generates fresh observations from the pinned PostgreSQL
reference with pg_trgm installed. Rust compares 420 complete extraction arrays
and 308 input pairs, checking exact float4send bytes for both similarity and
distance. Cases include punctuation, mixed case, repeated words, Unicode
separators and deterministic generated strings. A missing reference file or
unexpected case count fails the comparison; it cannot silently pass no cases.

Separate unit tests cover the 1 MiB bound, NUL rejection, maximum-size repeated
words and 16,807 short strings for canonical ordering, uniqueness and self
similarity. These checks award no complete upstream regression-file passes.

Next is durable extension/function identity and actual SQL dispatch, including
type and NULL semantics. The engine currently has float8 but lacks the float4
SQL type, so integration also requires real OID 700 values and four-byte wire
encoding. Returning float8 instead would break the PostgreSQL contract.
Threshold settings, word-similarity operators,
non-C collations, and GIN/GiST support remain explicit gaps.
