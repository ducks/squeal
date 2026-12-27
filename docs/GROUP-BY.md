# GROUP BY

Slice 011b129 groups filtered rows using typed expression keys. NULL values
share a group and duplicate key expressions are evaluated once. The
executor retains one representative input per key, then evaluates the
projection, DISTINCT, ORDER BY and pagination. Without ORDER BY there is
no guaranteed group order.

A bare grouping name resolves to an input column before a select-list
alias. Ordinals are one-based. Output and sort expressions may reference
a grouped expression, a grouped column, or a column of a table whose
entire primary key appears as grouping columns. That last rule applies
to each table alias independently. It permits grouping tags by ID while
reading their names and slugs. Joins, unique indexes and views do not
imply additional functional dependencies.

The grouping path accepts at most 128 key expressions and 10,000 input
rows. It charges keys and retained source values together against a
32 MiB budget. Each group also pays for its [SUM](SUM.md) accumulators.
The separate output and sort budgets still apply.
Grouped stored view definitions, volatile grouping keys, HAVING and
grouping sets remain unsupported. Ordinary views may supply input rows.

## Verification

Run in the project Nix shell with PostgreSQL 18.7 and Rust 1.86.

```sh
make lint test
cargo build --bin squeal && python3 tests/group_by.py
```

The live probe matched 49 PostgreSQL observations across simple and
extended execution, including column metadata, parameter reuse, group
membership, key dependencies and SQLSTATEs. Seven additional native
checks cover bounds and unsupported cases. Two Rust tests exercise
retained-key memory accounting and snapshot behavior when a primary
key is dropped.
