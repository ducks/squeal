# Text search query values

The built-in tsquery type (3615) and its array (3645) are visible in
pg_type. A query can be empty, a single operand, a flat conjunction or
a flat phrase chain.
The input routine preserves operand order and spelling. It normalizes
case and order for weight masks and writes the prefix flag first.

```sql
SELECT 'basil:b*a & garden:D'::tsquery::text;
-- 'basil':*AB & 'garden':D
```

## Phrase chains

A phrase operator specifies the distance from the preceding operand.
The accepted range is 0 through 16,384 inclusive. The default distance
of one prints as `<->`. Zero requires both words at the same position.
Discourse turns the normalized phrase into a conjunction before searching.

```sql
SELECT 'red:* <1> pepper <2> oil'::tsquery::text;
-- 'red':* <-> 'pepper' <2> 'oil'

SELECT regexp_replace('red:* <1> pepper <2> oil'::tsquery::text,
                      '<->|<\d+>', '&', 'g')::tsquery;
-- 'red':* & 'pepper' & 'oil'
```

## Representation

Text and binary parameters and results use the same representation after
decoding. Binary queries must encode the left-associated tree produced by
the flat syntax. PostgreSQL compares these values by node count, packed
size, operator and operand sort keys. On otherwise identical phrase
chains it compares distances from left to right, larger distances first.
Prefix and weight changes alone compare equal in SQL. WAL comparison
includes both modifiers so those updates persist.

The bounds are 256 operands, 2,047 bytes per operand and 64 KiB each for
text input and canonical output. Grouping, disjunction, negation and
mixed phrase and AND chains remain outside this slice. Invalid binary
inputs fail explicitly. Exact error details for malformed binary trees and notices for
empty queries remain open.

## Verification

```sh
make lint test
cargo build --bin squeal
python3 tests/query_type.py
python3 tests/query_regex.py
python3 tests/type_discovery.py
python3 tests/sql_differential.py --tsvector-only
```

Both WAL layouts matched 172 observations each against PostgreSQL 18.7.
These include text and binary round trips, metadata, SQLSTATEs, ordering,
rollback, distance changes, a 256-word phrase and recovery after a
modifier-only update. Native checks also exercise unsupported forms, an
oversized conjunction and malformed binary inputs.
Discovery matched 109 built-in type records and input
routines. The tsvector regression passed 46 differential statements and
973 protocol conversations.
