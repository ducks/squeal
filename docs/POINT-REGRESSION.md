# Point operations and spatial scans

POINT_TBL comes from test_setup. The unmodified point file passed
immediately after that setup on an isolated Squeal database.

Point comparisons and open-path membership use PostgreSQL's 1e-6
tolerance. Box containment compares the actual bounds. Distance uses
the same scaled hypotenuse calculation as circle distance. Point
subscripts select coordinates zero and one.

A GiST declaration over one point column builds a native packed R-tree.
Each leaf covers up to sixteen spatially sorted heap positions. Parent
nodes summarize child bounds. Point equality probes use a conservative
envelope and box containment probes use the queried rectangle. Scans
prune disjoint subtrees and recheck candidate rows. Inserts and row
replacement invalidate the derived tree. Index definitions survive
recovery and rebuild from the committed rows. Storage accounting reserves
space for all levels assuming every row has a non-NULL key.

The implemented scan shapes are a single column tested against a constant
point for approximate equality or a constant box for containment. Closed
path membership, multicolumn GiST, other operator classes, nearest-neighbor
ordering and PostgreSQL index page formats are outside this slice.
PostgreSQL 18.7 indexed probes over a mixed set containing NaN and
infinity returned inconsistent matches across rebuilds in local testing.
The differential uses its sequential scan as the reference for nonfinite
probes. Squeal keeps those candidates and rechecks the point predicate.

## Verification

The native pruning test checks the visited leaf positions on 1,024 rows.
The differential compares 39 observations, checks EXPLAIN for both access
predicates and verifies results again after process restart.

```sh
make lint test
cargo build --bin squeal && python3 tests/point_regression.py
```

Use a fresh Squeal database named regression with the PostgreSQL 18.7
test module and the pinned data directory enabled. Set REF to the
absolute reference build root and PORT to that server's port.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup point
```
