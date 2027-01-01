# Statistics import and reentrant DDL

An attribute statistics import checks new common values and histogram
bounds against [UUID domain constraints](UUID-DOMAIN.md). A constraint
can call a [PL/pgSQL function](ROUTINE-DDL.md) while the import has the
target table open.

* A [column type change](ALTER-DOMAIN.md) against the active table fails
  with SQLSTATE 55006 and the original statement and function context.
* A [domain cascade](DOMAIN-COLUMN-CASCADE.md) can remove the column in
  the staged catalog. The importer forwards the notice, checks that the
  attribute still exists and reports 42703 if it disappeared. No partial
  catalog change or statistic survives the failed statement.

The focused comparison matched 54 observations per WAL layout, including
savepoint recovery, suppressed notices, error contexts and restart.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/reentrant_stats.py && make lint'
TMPDIR=/tmp nix-shell --run 'cargo build --release --locked --bin squeal --bin squeal-regress'
TMPDIR=/tmp nix-shell --run 'target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile core-diagnostic --timeout-secs 3600'
```

On bca0a697 the unchanged stats_import file passed with test_setup in
three fresh release runs and in the full schedule. The [evidence](../evidence/milestones/630-reentrant-stats.json)
includes the focused driver, SQL checks, commands and output digests.

DDL callbacks during statistics import are limited to the bootstrap
role, ordinary persistent targets and the active table or its checked
domain. DDL against unrelated objects and multi-command procedures
remain unsupported. The general limitations on empty tables and
dependent columns also apply.
