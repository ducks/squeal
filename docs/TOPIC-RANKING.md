# Grouped topic search

Discourse finds matching posts with the [full-text predicate](QUERY-MATCH.md)
and groups them by topic. The default search selects the earliest matching
post number while ordering topics by the highest weighted score in each
group. The highest scoring post and the first matching post can differ.

[Simple CASE](CASE.md#simple-case) selects the category priority. The
category and topic state weights multiply as [exact decimals](NUMERIC-PRODUCT.md).
Combining that product with the real cover density score gives double
precision. MIN and MAX use PostgreSQL floating point order, including
NaN above positive infinity. Multiplication raises 22003 for overflow
from finite inputs or underflow to zero from nonzero inputs.

The limited groups receive [row numbers](ROW-NUMBER.md). A join on topic
ID and post number fetches the selected posts and a final sort restores
the order of the ranked groups.

## Verification

~~~sh
make lint test test-topic-ranking test-query-match test-grouped-joins
make test-sql
~~~

The PostgreSQL 18.7 comparisons include 32 simple CASE, 24 row number,
50 exact decimal and 48 ranking observations. The latter cover mixed types, NULLs,
infinities, overflow, underflow, prepared statements, and a grouped
search with a join back to the selected posts.

For a local replay, start from the stopped fixture and captured Rails
query described in [query matching](QUERY-MATCH.md). The following
probe copies the fixture before running the query.

~~~sh
PYTHONPATH=tests python3 evidence/runs/20261227-query-match/topic_probe.py
~~~

The signed-in search for garden returned posts 12 and 11 from topics
10 and 9, in that order. The [browser probe](DISCOURSE-REPLY.md) also
searches for shade in a new reply and checks the rendered result. The checks cover the default single-term
ranking. Custom ranking weights, phrase queries and arbitrary window
definitions remain outside this slice.
