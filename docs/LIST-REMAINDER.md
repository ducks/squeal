# Remainder partition keys

LIST partitioning accepts an integer column modulo a positive integer
constant. The catalog stores the divisor alongside the key column.
Routing, checks of existing rows and recovery use signed remainder,
including negative results. Plain random() defaults are stored as
expressions and evaluated per row using the session random stream.

The PostgreSQL 18.7 comparison matched 27 observations including signed
keys, a rejected batch, rollback, seeded random values, leaf and parent
reads, pg_get_partkeydef and restart. The unchanged copy file also loaded
the 10,000 rows of desc.data into alternating partitions. Its grouped
query requires the separate tableoid changes.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/list_remainder.py && make lint && python3 tests/partition_layout.py && python3 tests/random_functions.py && python3 tests/partition_keys.py'
```

General partition expressions, zero or negative divisors and inheritance
of arbitrary default expressions remain unsupported.
