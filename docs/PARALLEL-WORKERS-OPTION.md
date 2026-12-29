# Advisory table worker counts

CREATE TABLE WITH and ALTER TABLE SET accept parallel_workers on heaps.
The accepted count is 0 through 1024 inclusive. Integer options use
nearest-even rounding and accept quoted hexadecimal and octal integers.
The original option text is retained in pg_class.reloptions alongside
other heap parameters. RESET removes the option. The planner continues
to execute serially. This advisory value does not launch workers.

The test uses both variance transactions from PostgreSQL 18.7 numeric.sql.
It queries the relation and session settings in each transaction and after
ROLLBACK. It compares result rows, output types, SQLSTATEs, messages and
error details. Two additional restart paths cover an append log with a
checkpoint interval of 1000 and preallocated storage with a checkpoint
at each commit. This is focused compatibility and recovery evidence.
It makes no whole-file or parallel execution claim.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/parallel_workers_option.py && python3 tests/heap_options.py'
```

Each storage layout matched 79 PostgreSQL observations. Both before
and during the transactions, the scaled small-input variance returned
12 and the large-input variance returned 2.5000000000000000. The existing
18 heap option comparisons also matched. The integer validation helper
is shared with fillfactor. Partitioned parents reject storage parameters
with SQLSTATE 42809.
