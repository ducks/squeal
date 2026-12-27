# Multiple words and quoted search

On the synthetic forum, the signed-in member posts a reply starting with
"A second row of basil". The [browser probe](DISCOURSE-REPLY.md) runs
three searches against that new post.

| Search | Expected result |
| --- | --- |
| `row second` | The reply matches both words in any order. |
| `"row second"` | No result contains the reversed phrase. |
| `"second row"` | The results page shows the reply and links to post 3. |

Discourse passes the search string as a single quoted operand to
`to_tsquery`. Squeal tokenizes it with the same simple or English
configuration used for [indexing](SEARCH-VECTOR.md). Each word inherits
the prefix and weight filters. Token positions include English stop
words, so the normalized query for "row of basil" is `'row' <2> 'basil'`.

Direct SQL can check a [phrase](QUERY-TYPE.md) with `@@`. Each term must
match at the requested distance from the preceding term. All possible
end positions are retained for the next step. Stripped lexemes have
no positions and cannot satisfy a phrase.

Discourse [rewrites the distance operators](QUERY-REGEX.md) as AND
before matching and [ranking](QUERY-RANK.md). For a quoted phrase
it also checks the literal text using ILIKE against the post body
or topic title. This is why the reversed searches above differ.

## Verification

~~~sh
make lint test test-query-match test-search-tags test-topic-ranking
make test-sql
~~~

Run the [signed-in browser probe](DISCOURSE-REPLY.md) on a disposable
restore. After restart it verifies both word orders and the two-position
gap in the saved vector.

The PostgreSQL 18.7 comparisons include 105 search observations,
212 ranking observations and 172 query type observations per WAL layout.
They cover repeated terms, weight masks, overlapping prefixes, prepared
execution, binary values and phrase distances.

Supported query shapes are flat conjunctions and flat phrase chains.
Mixed operator trees, direct phrase ranking, custom ranking weights,
OR and negation remain unsupported. Index and query normalization
remain limited to the [bounded UTF-8 parser](SEARCH-VECTOR.md) with simple or English configuration.
