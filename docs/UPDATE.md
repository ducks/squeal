# UPDATE

```sql
UPDATE public.widgets SET a=b, b=a WHERE widgets.id=1 RETURNING id,a,b;
UPDATE widgets SET label=$1 WHERE id=$2 RETURNING id,label;
```

The second statement uses the extended query protocol. All assignments read
the original row, so the first statement swaps values. Each expression is
bound against the target table and coerced to the destination column type
using the INSERT assignment rules. Only predicates that evaluate to true
select rows. Omitting WHERE selects every row. RETURNING can list qualified or
unqualified columns, optionally with output aliases. Target columns report
the new values. The command count includes
matched rows even when an assignment leaves a value unchanged.

The parser accepts up to 128 individual column assignments. SET DEFAULT,
tuple assignments and arbitrary RETURNING expressions remain unsupported.

## UPDATE FROM

```sql
UPDATE timers t SET msecs = LEAST(t.msecs::bigint + x.msecs, 2147483647)
FROM (SELECT 1 id, 70 msecs, 0 idx UNION ALL SELECT 2, 90, 1) x
WHERE t.id = x.id RETURNING x.idx, t.msecs AS result;
```

The SELECT planner binds one FROM tree, including table aliases, derived
SELECTs, UNION ALL and joins. An alias hides the target name. SET assigns
only to the target. Its right hand side, WHERE and RETURNING can also read
the source. The executor materializes the source before changing any rows
so a self-join can return the previous values. Prepared executions read
the source again and check its column names and types.

Target and source together can have up to 512 columns. The target scan
checks at most 10,000 target and source pairs. Larger products fail before
any changes. A target row can change only once. Squeal picks the first
matching source row, so use a unique join for deterministic results.
RETURNING follows target scan order. In a repeat batch after intervening
updates, PostgreSQL returned the two rows in reverse order. The test checks
the first batch verbatim and compares the second batch's command count and
ordered table snapshot. No ordering guarantee is assumed.

Comma-separated sources, LATERAL and parameter inference within the FROM
tree remain open. The prepared test puts its parameter in WHERE.

## Validation

```sh
make lint test-row-mutations test-login-queries test
```

Squeal matched 80 PostgreSQL 18.7 observations on each WAL layout. The test
compares result metadata, inferred parameter OIDs, command counts, rows
and SQLSTATEs, including rollback, late arithmetic and constraint failures,
then reopens Squeal under both append and preallocated WAL layouts.
