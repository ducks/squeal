# MAC addresses

Both address widths store lowercase, colon-separated pairs of hexadecimal
digits. Byte order and lexical order coincide. Six-byte inputs to
`macaddr8` expand with `ff:fe` after the first three bytes. Narrowing requires
that same pair, otherwise it fails with SQLSTATE 22003. The operators
`~`, `&` and `|` act on each byte. The `trunc` overloads clear everything
after the first three bytes. The function `macaddr8_set7bit` sets bit 1
in the first byte.

Both address types support ordered keys and single-column nonunique
hash indexes. Hash indexes store a stable FNV-1a hash of the canonical
text and the position of each row, retaining collisions and duplicates.
Nulls have a separate marker. Index maintenance shares the bounded posting
storage and replay checks with GIN. Existing serialized GIN indexes omit
the method flag. Query execution still scans rows. PostgreSQL on-disk
formats and binary address wire values are outside this slice.

## Verification

The focused test compares 29 observations with PostgreSQL, including
malformed addresses, casts, bitwise operators, indexed mutations and
index definitions. It also checks recovery from append checkpoints and
preallocated WAL. A unit test corrupts a bucket and checks rejection.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/mac_addresses.py
python3 tests/discovery_address_money.py
python3 tests/discovery_scalar_arrays.py
python3 tests/gin_tsvector.py
~~~

Both unchanged PostgreSQL 18.7 regression files passed on a fresh
Squeal listener. Set `PORT` to the listener's loopback port.
~~~sh
root=$PWD
out=$(mktemp -d)
(
  cd "$out" || exit 1
  LC_ALL=C TZ=UTC PGTZ=UTC \
    "$root/.cache/reference/install/lib/postgresql/pgxs/src/test/regress/pg_regress" \
    --use-existing --inputdir="$root/.cache/postgresql-18.7/src/test/regress" \
    --bindir="$root/.cache/reference/install/bin" --host=127.0.0.1 \
    --port="$PORT" --user=tester --dbname=postgres macaddr macaddr8
)
~~~
