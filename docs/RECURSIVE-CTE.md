# Recursive category traversal

A top-level WITH RECURSIVE can define one query with a seed SELECT and one
recursive SELECT. Each round sees the rows admitted in the previous round.
UNION drops duplicate rows across all rounds, including repeated NULLs.
UNION ALL retains duplicates. Signed integer addition checks overflow and
uses the wider operand type. SELECT targets can omit AS before an alias.

The outer SELECT must read the recursive result directly. The recursive
term can use tables and inner joins with one reference to the working
table. Output types must match and are limited to signed integers, text
and booleans. Nested membership queries, aggregate recursion, multiple
CTEs and sorting or pagination inside the UNION are outside this slice.
The result is materialized before outer filtering and pagination. The
limits are 128 recursive steps including the terminating empty step,
10,000 retained rows and a 32 MiB result budget including deduplication.

Run in the project Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
cargo build --bin squeal && python3 tests/recursive_cte.py
make lint test
```

The PostgreSQL probe matched 22 observations, including duplicate paths,
cycles, empty inputs, NULLs, names, types and prepared parameters. Five
native checks exercise termination limits and integer overflow. On the
[development fixture](TAG-VISIBILITY.md), the category lookup succeeded.
The next suggested topic query failed at IS DISTINCT FROM.

The following slice added [NULL-safe comparisons](DISTINCT-FROM.md) for this query.
