# Partial unique btree indexes

Slice 011b95 adds WHERE to unique indexes on columns. PostgreSQL checks
the predicate before uniqueness. A FALSE or NULL result excludes the row
even under NULLS NOT DISTINCT. A TRUE result applies the existing unique
key rules to all key columns.

Ordinary and unique indexes share the bounded [predicate evaluator](PARTIAL-BTREE-INDEXES.md).
CREATE binds the expression even on an empty table. Stored definitions
without a predicate still cover every row. Recovery checks each stored
definition against the table. INSERT and COPY rebuild the matching key
set and check staged rows against it before publishing the batch.
Prepared inserts use the indexes present at execution time.

Unique INCLUDE, explicit unique key ordering, expression keys, partial
GIN indexes and planner scans remain open. Rebuilding key sets on writes
still costs a table scan.

## Reproduce

Run in the project Nix shell.

```sh
make lint test test-unique-indexes
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-partial-unique-indexes/strict --timeout 1800
```

Strict replay created 66 indexes, including the partial unique index on
non-NULL child execution IDs at line 32429. It stopped at line 32478 on
the expression key in `idx_dwf_data_tables_on_lower_name`. The parser
returned 42601 at the opening parenthesis after `lower`. The psql exit
code was 3 and the run did not time out. Full restore remains open.

## Qualification

Lint, 383 Rust tests, 22 Python tests and 190 storage tests across 21
suites passed. Coverage includes ten checksummed corruption cases and
50 CREATE and DROP publication fault scenarios across both WAL layouts.

The live index suite matched PostgreSQL on 183 statements and checked
prepared inserts and fragmented COPY. The broader SQL suite matched
2,074 statements. The known constant-cast error timing gap remains.
The upstream regression schedule was not rerun.
