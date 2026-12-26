# Unique indexes on lower

Slice 011b96 handles unique btree keys written as `lower(name)` or
`lower((name)::text)` on a text or varchar column. The pinned PostgreSQL
cluster uses the C locale, so only ASCII uppercase letters change.
This preserves both the key byte charge and distinctions such as Ä and ä.

The index definition stores the positions of transformed keys. Missing
metadata means every key is a plain column. Positions must be strictly
increasing, in range and backed by text or varchar. Checking positions
allows the same column to appear both unchanged and folded. The executor
applies the transformation to copied key values after the row passes
the predicate. Stored rows retain the original spelling.

The live suite covers generated names, duplicate builds, both NULL
policies, partial and composite indexes, rollback, prepared INSERT and
fragmented COPY. Recovery checks include twelve checksummed checkpoint
and WAL mutations, including a change that introduces a duplicate.
Ordinary expression indexes, general lower calls, computed inputs and
other collations remain open.

## Reproduce

Run inside the project Nix shell.

```sh
make test-unique-indexes lint test
make test-storage
make test-sql
cargo build --release --bin squeal && python3 tests/strict_restore.py --binary target/release/squeal --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261225-lower-unique-keys/strict --timeout 1800
```

The unchanged dump created 116 indexes and stopped on line 32828 with
SQLSTATE 0A000. The second key of `idx_leaderboard_scores_lb_date` is a
date column. The psql exit code was 3 and the run did not time out.

Lint, 384 Rust tests, 22 Python tests and 193 storage tests across 21
suites passed. The live comparisons matched 183 existing index statements
and 37 lower key statements. The broader SQL suite matched 2,074 statements.
Known error phase and COALESCE metadata differences remain. The upstream
regression schedule was not rerun.
