# Tuple identifier values

A `tid` stores an unsigned 32-bit block number followed by an unsigned
16-bit offset. The type has OID 27, array OID 1010 and length 6.
The binary format stores both integers in network byte order. Text input
follows the pinned PostgreSQL 18.7 build's 64-bit unsigned conversion
and accepts signed block representations. For instance, `(-1,0)`
renders as `(4294967295,0)`.

~~~sql
CREATE TABLE pointers (location tid);
INSERT INTO pointers VALUES ('(10,2)'), ('(2,11)'), (NULL);
CREATE INDEX locations ON pointers (location);
SELECT min(location), max(location) FROM pointers;
~~~

Comparison, ordering, grouping, extrema and B-tree keys compare block
numbers first, then offsets. The SQL functions include tidin, tidout,
tidsend, the six comparison functions, bttidcmp, tidlarger and tidsmaller.
The extended protocol accepts and returns binary scalar values. Arrays
use text exchange.

## Verification

Run in the Nix shell with PostgreSQL 18.7 installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/tid.py
python3 tests/type_discovery.py
python3 tests/discovery_scalar_arrays.py
python3 tests/sum.py
~~~

The TID differential compares 72 observations including malformed input,
wire data, SQLSTATE, messages and cursor positions. It restarts both
append and preallocated layouts and rechecks stored rows and extrema.

The unchanged upstream file still fails. The first difference follows
`SELECT min(ctid) FROM tid_tab`. Squeal has no physical heap tuple
addresses. The system column `ctid`, latest visible tuple lookup via
`currtid2`, materialized views and the partitioned relation cases remain
outside this slice. No upstream test credit is claimed.

To reproduce against a fresh Squeal server, set PORT and run from the
repository root.

~~~sh
prefix=$PWD/.cache/reference/install
LC_ALL=C PGTZ=UTC TZ=UTC "$prefix/lib/postgresql/pgxs/src/test/regress/pg_regress" \
  --use-existing --inputdir="$PWD/.cache/postgresql-18.7/src/test/regress" \
  --outputdir="$(mktemp -d)" --bindir="$prefix/bin" --host=127.0.0.1 \
  --port="$PORT" --user=tester --dbname=postgres tid
~~~
