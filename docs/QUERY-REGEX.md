# Regular expression replacement

Discourse rewrites search phrase operators in the text representation of
a query. This expression produces the text 'red' & 'pepper' & 'oil'.

~~~sql
SELECT regexp_replace('''red'' <-> ''pepper'' <12> ''oil''',
                      '<->|<\d+>', '&', 'g')
~~~

The four-text-argument function (OID 2285) uses the bounded
[regular expression parser](SEARCH-FIELDS.md) with ASCII bracket
expressions, [optional groups](OPTIONAL-REGEX.md) and flat alternatives.
It selects the longest match at the earliest possible character and
expands the replacement text. The g flag repeats this process
over non-overlapping matches. After an empty match the scan advances
one Unicode character. Without g it stops after the first match.
A NULL argument returns NULL.

The c, s and t flags request the supported defaults of case-sensitive
matching, ordinary newlines and tight syntax. The
[replacement extension](REGEXP-REPLACEMENTS.md) adds ASCII case folding,
capture and whole-match references, literal backslashes, and integer start
and occurrence arguments. Named classes and group repetition remain outside
the supported subset.
The input is limited to 256 KiB, the pattern to 4096 bytes and the result
to 32 MiB. The product of the input and pattern byte counts, each raised
by one, cannot exceed 4,194,304.

## Reproduction

~~~sh
make lint test
cargo build --bin squeal
python3 tests/query_regex.py
python3 tests/search_fields.py
~~~

The focused suite matched 17 observations against PostgreSQL 18.7,
including 242 input and pattern pairs with both global and first-only
replacement, text and binary prepared executions, function identity,
NULLs and SQLSTATEs. The searchable field suite matched all 27
observations. Native checks verify explicit syntax and capacity limits.
These checks cover rewriting text independently of search query parsing,
matching and ranking.
