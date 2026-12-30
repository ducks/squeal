# SQL value functions in expressions.sql

Slice 504 covers the opening 19 statements of PostgreSQL 18.7 expressions.sql.
The comparison uses unchanged SQL from the pin, additional SQL for column
metadata, clock casts, schema lists and warning suppression, and separate
live servers. Clock checks compare expressions over one transaction time,
since an absolute timestamp from one server cannot be compared to the other.

Run from the repository root with the pinned reference available.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/expression_compat.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/sql_differential.py --current-timestamp-only'
TMPDIR=/tmp nix-shell --run 'python3 tests/timetz.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

All 57 observations matched, including returned column names, type OIDs,
modifiers, values and warning fields. The clock suite matched 41 clock/default
and 184 timestamptz conversations exactly plus SQLSTATE in eight error cases.
The timetz suite passed 98 comparisons, nine wire conversations and restart.
Both strict lint runs passed.

Search path checks cover the bootstrap role and visible schemas, including
named paths, missing names, empty paths, explicit pg_catalog and the default
path. Additional role-specific schema USAGE grants and temporary schemas are
not modeled by this lookup. Precision warnings apply to the SQL value
functions in session statements. This does not extend the precision grammar
of ordinary type modifiers or propagate warnings out of nested routine parsers.
View deparsing, planner output and non-strict user operators later in the file
are outside this check. No whole-file pass or operational claim follows.
