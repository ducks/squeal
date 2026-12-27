# Cover density for a single search term

Discourse ranks posts with the default weights and normalization 32.
In a one-term query each matching position supplies one complete cover.
An exact lexeme or a prefix can select positions, optionally filtered
by the query's weight mask. A stripped lexeme counts toward document
length but supplies no positions. Empty queries and absent terms score
zero. SQL NULL arguments produce NULL.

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

The reference run collected 97 observations including all 64 normalization
masks, overlapping prefix positions, weight filters, stripped entries,
NULLs, sorted post scores and repeated prepared statements with binary
float4 results. The differential run also checks that Squeal rejects
multi-operand ranking. This slice excludes custom weight arrays and
multi-term proximity scoring.
