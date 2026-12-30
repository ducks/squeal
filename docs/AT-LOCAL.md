# Timestamp views and local time zones

Slice 491 enables standalone VALUES through the existing bounded row-set
parser. This lets the timestamp AT LOCAL and unary timezone expressions run
inside the same transaction as SET LOCAL TIME ZONE. Timestamp literals in
pretty-printed view definitions now use the session's DateStyle and TimeZone.
Views without a FROM clause can use the supported expression printer.

The table scan planner accepts timestamp zone conversion as a computed
filter. EXPLAIN keeps function and infix notation distinct. An ordinary
primary key on the input column supplies no direct bound for this conversion.

## Evidence

The live comparison matched 123 observations against PostgreSQL 18.7. It
runs the SQL statements at timestamptz.sql lines 655–673 and 678–682,
omitting psql display controls. It compares column names, type OIDs,
modifiers, rows, command tags and error fields. Additional cases check
rollback, DST transitions, nulls, infinities, ISO and Postgres DateStyle,
and plan text alongside returned rows in three zones. The second connection
reads the view and table after restarting Squeal. The timestamp AT TIME ZONE,
time zone and lateral VALUES suites matched 134, 49 and 20 checks respectively.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/at_local.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/at_local.py && python3 tests/timestamp_at_zone.py && python3 tests/time_zones.py && python3 tests/lateral_values.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal'
TMPDIR=/tmp nix-shell --run 'rustc --version && make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'rustc --version && CARGO_TARGET_DIR=target/previous make lint'
```

The server unit suite passed 480 tests with six ignored.
Both strict lint runs passed with Rust 1.99.1 and 1.86.0.

## Limits

Standalone VALUES keeps the existing row-count and expression restrictions.
The view printer remains limited to simple projections with supported
expressions and ordering. Grouping, joins and set operations still lack a
general deparser. The scan checks cover EXPLAIN (COSTS OFF) on a single
table. These checks establish neither full timestamptz.sql compatibility
nor general durability.
