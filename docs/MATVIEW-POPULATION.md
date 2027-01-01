# Materialized view population

CREATE MATERIALIZED VIEW and REFRESH MATERIALIZED VIEW can skip
evaluation with WITH NO DATA. The catalog records unpopulated
materialized view OIDs. A normal refresh installs the new rows and
clears the marker in a staged catalog, even when it produces zero rows.
Dropping the view removes its marker. Older catalogs default to populated.

The pg_class.relispopulated column follows that state. Binding can read
the descriptor while execution rejects scans of an unpopulated view.
A direct COPY TO reports SQLSTATE 0A000 and the refresh hint. A SELECT
reports 55000. The two concurrent refresh errors distinguish a missing
population from conflicting command options.

The PostgreSQL 18.7 comparison matched 58 observations on each of the
append and preallocated WAL layouts. It covers the final materialized
view commands from copy.sql, error hints, COPY frames and command tags,
rollback in both directions, empty results, drop and recreation, and
recovery over three restarts per layout.
The five related suites and lint also passed.

```sh
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; cargo fmt && cargo build --bin squeal && python3 tests/matview_population.py'
TMPDIR=/tmp nix-shell --run 'for t in materialized_views pg_class copy_stdout copy_export routine_maintenance; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; make lint'
```

The existing stored query and memory limits still apply. Refresh uses
the serialized catalog writer. These checks do not establish PostgreSQL
concurrent refresh isolation or a whole COPY regression pass.
