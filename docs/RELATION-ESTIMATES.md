# Relation estimates

The catalog stores imported page, tuple, all-visible and all-frozen estimates
by relation OID. A partial update retains other fields. PostgreSQL permits
negative page values, including the partitioned-table sentinel, and fractional
tuple counts. Nonfinite tuple counts and values below -1 are invalid. Loading
a catalog validates both the values and ownership by a table or index.

Estimates are separate from the column sample used by the planner.
ANALYZE, VACUUM and TRUNCATE invalidate imported estimates, and dropping a
relation removes its entry. Older catalogs can omit this metadata. Index
creation preserves the parent table's imported statistics. Ordinary ordered
indexes use their entry count at creation and an allocation-based page estimate.

These are estimates. Squeal does not emulate PostgreSQL physical page splits,
visibility maps, freezing, or all index access method layouts. For tables with
a row sample but no imported estimate, pg_class reports zero pages for empty
tables and one for nonempty ordinary tables. An analyzed partitioned parent
reports -1. TRUNCATE resets index page and row counts to 0 and -1. User-facing
restore calls, privileges and statistics locks are separate slices.
No whole upstream file pass is claimed here.

## Validation

```sh
nix-shell --run 'cargo build --bin squeal && python3 tests/relation_estimates.py'
nix-shell --run 'cargo test --bin squeal relation_estimates'
nix-shell --run 'python3 tests/analyze.py && python3 tests/truncate_checkpoint.py'
nix-shell --run 'make lint'
```

Fourteen estimate observations and 26 existing ANALYZE checks matched
PostgreSQL 18.7. Both WAL layouts passed 37 truncation and checkpoint
comparisons each. The Rust test verifies partial updates, invalid values,
catalog serialization, orphan detection, truncation and drop behavior.
The Rust test and lint passed.
