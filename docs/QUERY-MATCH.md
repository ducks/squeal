# Matching indexed search terms

The signed-in user lookup issues a prefix search over user_search_data.
Discourse builds a [typed query](QUERY-TYPE.md) using to_tsquery and
[rewrites phrase operators](QUERY-REGEX.md) in its text representation.
The user lookup also filters custom fields with ILIKE.

Squeal normalizes each plain ASCII query word with the same simple or
English configuration as [indexing](SEARCH-VECTOR.md). English stop
words drop out. An empty query matches nothing. Each remaining operand
must match a lexeme, with optional prefix and position weight filters.
Stripped lexemes can satisfy a match but contribute no score.
The executor scans rows. It does not use GIN for these predicates.

The post score uses [cover density](QUERY-RANK.md) and int4 bitwise OR
to combine normalization flags. For example, the tag and body matches
in the browser probe contribute 0.2 and 0.1 before normalization.

~~~sql
SELECT post_id, ts_rank_cd(search_data, to_tsquery('english', 'basil:*ABCD'), 0|32) AS score
FROM post_search_data
WHERE search_data @@ to_tsquery('english', 'basil:*')
ORDER BY score DESC, post_id;
~~~

## Verification

~~~sh
make lint test test-query-match test-search-tags
make test-sql
~~~

PostgreSQL 18.7 matched 40 query observations including repeated
prepared executions and an ordered result set. The ranking suite
matched 97 observations. Both WAL layouts passed 110 query type checks
and 46 LIKE comparisons each. The replacement suite matched 17 checks.

The [browser probe](DISCOURSE-REPLY.md) runs against a copy of the
synthetic restore. After restart it runs the search expression against
the actual reply index. The full topic search page remains open.

On a fresh copy of the stopped restore, the signed-in topic query for
garden returned topic IDs 9 and 10 when run through its GROUP BY without
the ordering or outer wrapper. The complete query stops at
`row_number() over()`. Running the inner query separately also exposed
simple CASE in the category priority ordering. Local evidence includes
the captured query and probe in `evidence/runs/20261227-query-match/`.

~~~sh
PYTHONPATH=tests python3 evidence/runs/20261227-query-match/topic_probe.py
~~~

Quoted multiword normalization, OR, NOT, grouping, phrase searches,
multi-term ranking, custom weights and general text search dictionaries
are outside this slice.
