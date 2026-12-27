# Searchable custom fields

The user search query filters custom field names before extracting
the numeric ID and joining it to the field definition.

```sql
SELECT c.*
FROM user_custom_fields c
JOIN user_fields f ON f.id = replace(c.name, 'user_field_', '')::integer
WHERE c.user_id = 2 AND f.searchable AND c.name ~ '^user_field_\d+$'
```

replace(text, text, text) replaces non-overlapping literal occurrences
from left to right. An empty search string leaves the input unchanged.
Expansion is limited to 32 MiB.

The case-sensitive `~` and `!~` operators accept literal characters, escaped
punctuation, a leading ^, a trailing $, dot (including newline), ASCII
digits (\d under the C locale) and the quantifiers *, + and ?. They
match Unicode characters without backtracking. The pattern is limited
to 4096 bytes and the product of terms and input bytes to 4,194,304.
ASCII bracket expressions support lists, ranges and negation, including
`[a-zA-Z_0-9]`, `[^0-9]` and `[]-]`. A name input retains its 63-byte
limit. An inferred pattern has type text and retains its full length.
The negated operator returns NULL for NULL inputs. Grouping, named
classes, escapes inside brackets, non-ASCII class members, alternation,
lookaround, counted repeats and backreferences remain unsupported.

Both operations yield NULL on NULL arguments. Simple inner joins with
a regex conjunct use the existing filter pushdown to exclude unrelated
names before evaluating integer casts in the ON clause. The outer
filter still applies.

## Verification

```sh
make lint test test-sql
cargo build --bin squeal
python3 tests/search_fields.py
python3 tests/search_fields.py evidence/runs/20261226-boot/store
```

The focused suite matched 27 PostgreSQL 18.7 observations including
255 input and pattern pairs, inferred text parameters, text and binary
wire values, and a join with searchable, hidden, unrelated and malformed
names. The optional last command copies the stopped synthetic restore
and runs the original query. Both field tables were empty in that
fixture and the lookup returned zero rows.

A matching ID outside the int4 range raises 22003. The test isolates
that row. With an earlier valid row in the same query, Squeal streamed
the valid row before the error while the reference emitted none.

The name cases in `make test-sql` compare both operators against
PostgreSQL 18.7 with stored names, ranges, malformed patterns and
prepared statements. The unchanged upstream name test matched through
the final table query and DROP TABLE. The first difference on this
branch concerned notices from the following DO block.
