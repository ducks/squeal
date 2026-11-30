# SELECT preparation and description

The SELECT path now separates binding from runtime evaluation. An internal
prepare_select function resolves source shapes, expressions, filtering, ordering
and pagination into a PreparedSelect. Its describe method returns column names
and types directly from the bound projections. Existing SELECT execution uses
that same plan; there is no second SQL implementation for prepared queries.

Preparation does not evaluate table functions, JOIN predicates, WHERE predicates,
projections or LIMIT/OFFSET counts. Missing names, incompatible types and invalid
literal input conversions can still fail during binding. This is not a guarantee
that every error is deferred: PostgreSQL also distinguishes parse analysis,
binding, planning and execution, and its constant-folding behavior remains broader.

The plan borrows an immutable catalog view. Rust prevents catalog mutation while
it is retained; preparation neither clones nor scans table rows. Execution still
materializes bounded inputs and applies the existing row/payload limits. This
borrowing API is deliberately internal and short-lived. It is not a cache of
session-level prepared statements; schema invalidation and long-lived plans need
their own design before wire-level retention is implemented.

The original preparation slice did not add parameter syntax, SQL PREPARE, protocol Parse/Describe,
DDL/DML preparation or extended-cycle transactions. The real Ruby pg extended
query gate remains unqualified. Typed parameters are next, using the separate
binding phase rather than substituting parameter values into SQL or executing a
query with fabricated inputs to discover its shape. Slice 007c subsequently adds
[explicitly typed internal parameters](PARAMETERS.md); protocol support is still pending.

## Validation

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

Targeted tests use the actual binder and executor to distinguish preparation from
runtime evaluation, and compare described metadata with final result metadata.
The existing PostgreSQL differential, wire, transaction, storage and unchanged
upstream tests protect the execution path. See [reference audit](PREPARE-AUDIT.md)
for PostgreSQL phase semantics and the limits of this foundation.

The command passed: 22 Rust tests including four preparation regressions, six
bootstrap tests, all 363 PostgreSQL differential statements and comparison
scripts, 14 wire tests, seven transaction tests, 16 storage tests, formatting
and Clippy. The unchanged boolean run passed at
evidence/runs/1796016698323540917-3022769-squeal/report.json, recorded before
commit with a dirty working tree. Whole-test coverage remains 2/235.
