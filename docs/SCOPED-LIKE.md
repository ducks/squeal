# Schema-qualified LIKE sources

CREATE TABLE resolves each LIKE source independently from the target schema
before expanding its [column definitions](TABLE-LIKE.md). A qualified name
can select a source in another user schema, while an unqualified name
follows the search path. Session-local sources retain their temporary
identity. Mixing permanent and temporary catalogs is still unsupported.

The new table owns its rows and storage settings. NOT NULL constraints
are copied, defaults require INCLUDING DEFAULTS, and LIKE alone does
not copy primary keys. The focused test uses the opening four statements
of stats_import.sql unchanged. It verifies composite, range and array
descriptors, storage options, independent rows, shadowing, failure and
rollback, copied defaults and recovery.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/scoped_like.py && python3 tests/table_like.py && python3 tests/scoped_composites.py && make lint'
TMPDIR=/tmp nix-shell --run 'bash /tmp/sqstats.sh target/debug/squeal'
```

The local driver uses the focused script from
[the relation statistics evidence](../evidence/milestones/613-restore-relation-stats.json).
Only a complete file match counts as an upstream pass.

All 38 new comparisons and 59 scoped composite observations matched
PostgreSQL 18.7 in both WAL layouts. The existing 62 LIKE observations
and lint passed. The native test additionally verified that a shadowing
temporary source rejects a mixed-catalog copy with SQLSTATE 0A000.

The unchanged setup passed. The stats_import clone was created without
error, reducing the diff from 765 to 762 added and removed lines relative
to milestone 613. The following expression index and attribute statistics
operations still failed on this branch.
