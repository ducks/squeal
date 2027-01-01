# UUID domains

A domain over UUID may include a scalar CHECK that calls a boolean
function with VALUE. The domain stores the routine OID. Normal casts
execute that function, including for NULL arguments. A false result
raises SQLSTATE 23514. A NULL result passes. Recovery verifies the
signature and identity without invoking user code on stored rows.

PostgreSQL 18.7 matched 54 observations on each WAL layout. These
include schema-local CHECKs, invalid routine signatures, explicit and
omitted NULLs, array input, transactional replacement and rollback,
multi-row failure, UPDATE, DROP FUNCTION dependencies, restart and
schema cleanup. Constraint errors compare both message and name.
All six related comparison suites and lint also passed.

```sh
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/uuid_domain.py'
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 nix-shell --run 'for t in scoped_domains domain_functions schema_cascade enum_domains range_domains multirange_domains; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 nix-shell --run 'make lint'
```

Checks accept one function of UUID returning a scalar boolean. General
CHECK expressions, binary domain arrays and mutable callbacks during
statistics import remain outside this slice. Replacing a check function
can change later conversions in the same session immediately. PostgreSQL
can retain its previous check plan until a new session. Stored rows are
not retroactively rechecked on replacement.
