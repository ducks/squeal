# Cover density for single terms and flat conjunctions

Discourse ranks posts with the default weights and normalization 32.
In a one-term query each matching position supplies one complete cover.
An exact lexeme or a prefix can select positions, optionally filtered
by the query's weight mask. A stripped lexeme counts toward document
length but supplies no positions. Empty queries and absent terms score
zero. SQL NULL arguments produce NULL.

A cover is a minimal interval of matching hits that includes every
operand. Each hit records the latest occurrence of every operand it
satisfies. When the earliest of these occurrences advances, a cover
ends at the current hit. This counts overlapping covers. A single
positioned lexeme can satisfy both a prefix and an exact term or
several identical terms. It contributes its weight only once per cover.

The score sums the harmonic mean of hit weights in each cover divided
by one plus the number of intervening nonmatching positions. When
several hits share a position and the computed gap count would be
negative, the estimate is half the number of steps between the hits,
rounded down. For normalization bit 4, distances are measured between
successive cover centers.

The default scores for A through D are 1, 0.4, 0.2 and 0.1. The engine
uses PostgreSQL's float4 weights, accumulates in double precision and
returns a float4. It applies the selected divisions in bit order.

| Bit | Divisor |
| --- | --- |
| 1 | Natural log of one plus document length |
| 2 | Document length |
| 4 | Number of covers divided by the sum of reciprocal positive gaps, when defined |
| 8 | Number of distinct lexemes |
| 16 | Base-two log of one plus the distinct lexeme count |
| 32 | One plus the score after prior divisions |

PostgreSQL 18.7 returned 0.23076923 for the tag and body example below.
A title hit at weight A outranks it at 0.5. A body-only hit scores
0.09090909. A document with no matching lexeme scores zero.

```sql
SELECT ts_rank_cd('basil:9C,14'::tsvector, 'bas:*ABCD'::tsquery, 32);
```

## Validation

Run with the pinned reference and the integrated search build.

```sh
cargo build --bin squeal
python3 tests/query_rank.py
```

Squeal matched 212 PostgreSQL observations including all 64 normalization
masks, overlapping prefix positions, weight filters, stripped entries,
NULLs, sorted post scores and repeated prepared statements with binary
float4 results. Conjunction cases include shared hits, multiple
overlapping covers, 256 repeated operands, normalized search terms
and coincident positions at the tsvector limit. Custom weight arrays
and phrase ranking remain unsupported.
