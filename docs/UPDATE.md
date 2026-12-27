# Single-table UPDATE

```sql
UPDATE public.widgets SET a=b, b=a WHERE widgets.id=1 RETURNING id,a,b;
UPDATE widgets SET label=$1 WHERE id=$2 RETURNING id,label;
```

The second statement uses the extended query protocol. All assignments read
the original row, so the first statement swaps values. Each expression is
bound against the target table and coerced to the destination column type
using the INSERT assignment rules. Only predicates that evaluate to true
select rows. Omitting WHERE selects every row. RETURNING lists unqualified
column names and reports the new values. The command count includes
matched rows even when an assignment leaves a value unchanged.

The parser accepts up to 128 individual column assignments. SET DEFAULT,
tuple assignments, target aliases, UPDATE FROM and arbitrary RETURNING
expressions are outside this slice.

## Validation

```sh
cargo build --bin squeal && python3 tests/update.py
```

Squeal matched 50 PostgreSQL 18.7 observations on each WAL layout. The test
compares result metadata, inferred parameter OIDs, command counts, rows
and SQLSTATEs, including rollback, late arithmetic and constraint failures,
then reopens Squeal under both append and preallocated WAL layouts.
