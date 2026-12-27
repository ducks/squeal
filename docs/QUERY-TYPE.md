# Text search query values

The built-in tsquery type (3615) and its array (3645) are visible in
pg_type. A query can be empty, a single operand, or a flat conjunction.
The input routine preserves operand order and spelling. It normalizes
case and order for weight masks and writes the prefix flag first.

```sql
SELECT 'basil:b*a & garden:D'::tsquery::text;
-- 'basil':*AB & 'garden':D
```

Text and binary parameters and results use the same representation after
decoding. Binary queries must encode the left-associated tree produced by
the flat syntax. PostgreSQL compares these values by node count, packed
size and operand sort keys. Prefix and weight changes alone compare equal
in SQL. WAL comparison includes both modifiers so those updates persist.

The bounds are 256 operands, 2,047 bytes per operand and 64 KiB each for
text input and canonical output. Grouping, disjunction, negation and
phrase operators remain outside this slice. Invalid binary inputs fail
explicitly. Exact error details for malformed binary trees and notices for
empty queries remain open.

## Verification

```sh
make lint test
cargo build --bin squeal
python3 tests/query_type.py
python3 tests/type_discovery.py
python3 tests/sql_differential.py --tsvector-only
```

Both WAL layouts matched 110 observations each against PostgreSQL 18.7.
These include text and binary round trips, metadata, SQLSTATEs, ordering,
rollback and recovery after a modifier-only update. The native checks
also exercise unsupported forms, an oversized conjunction and malformed
binary inputs. Discovery matched 109 built-in type records and input
routines. The tsvector regression passed 46 differential statements and
973 protocol conversations.
