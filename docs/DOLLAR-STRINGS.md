# Dollar-quoted strings

Squeal recognizes PostgreSQL dollar-quoted string literals, including empty and
identifier-style tags. Matching is case-sensitive. Quotes, backslashes, comments,
semicolons and parameter-looking text inside the delimiter remain literal text.

```sql
SELECT $body$BEGIN; RETURN NEW; END$body$::text;
SELECT $$literal $1$$::text, $1::text;
```

The second example is an extended-protocol prepared statement with one parameter.
The first `$1` is string content, not another parameter reference.

Tag rules follow the pinned PostgreSQL scanner, including non-ASCII characters
and tags longer than the identifier storage limit. An identifier immediately
before a dollar delimiter still consumes its dollar characters as part of that
identifier. The first exact closing delimiter ends the literal; different tags
do not nest or change the active delimiter. Unterminated literals report 42601
at the opening delimiter using character positions rather than UTF-8 byte offsets.

The lexer tracks byte offsets incrementally and searches the remaining input
without copying the whole suffix. Existing one-MiB protocol frame and SQL token
limits remain in force. This adds no function execution, string-concatenation
grammar or multi-statement support. Errors for trailing unsupported syntax may
still differ from PostgreSQL, including an early delimiter followed by junk.

`make test-dollar-strings` compares 42 successful simple/extended conversations
and seven error codes against PostgreSQL 18.7. It covers Unicode and long tags,
body syntax, defaults, inserts, reads and real prepared parameters. A malformed
Unicode-prefixed literal also checks the exact error position. Three lexer unit
tests cover opacity, positions, parameters and long delimiter/body combinations.
These checks award no additional whole upstream regression-file passes.

This supplies body-token syntax for the subsequent
[durable function definitions](TRIGGER-FUNCTIONS.md) and native body compiler.
Trigger attachment and row-writer execution remain unfinished.
