# Lateral statistics transfer

A simple-query SELECT can pass row values to pg_restore_attribute_stats
through CROSS JOIN LATERAL. Squeal binds the projected columns and arguments
against the input relation, materializes a bounded snapshot, then applies
updates to a staged catalog. One invalid target rolls back the entire
statement. An unordered query can return earlier rows before the error.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/lateral_stats.py && make lint'
TMPDIR=/tmp nix-shell --run 'bash /tmp/sqstats.sh target/debug/squeal'
```

Sixteen comparisons per WAL layout matched PostgreSQL 18.7. They cover
filtered transfers, rollback, a second-row error after a successful row,
typed values, output fields and restart. In the local test_setup and
stats_import diagnostic, five table attributes transferred. Both table
EXCEPT checks returned zero rows. The expression index and reentrant
domain cases still differed. No complete file pass is claimed.

The source is one relation. Project ordinary scalar columns and the
function alias followed by .* as the final item. Grouping, limiting,
temporary destinations and general lateral routines are unsupported.
Transfers apply in materialized row order. Use distinct destination keys
when ordering results, since repeated writes can depend on execution order.
