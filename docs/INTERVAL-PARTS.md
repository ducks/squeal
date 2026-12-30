# Interval field extraction (457)

EXTRACT returns exact numeric fields and date_part returns double precision.
Week uses the day component divided by seven. Quarter follows the sign of
total months. For infinity, fields that cycle return NULL and unbounded
fields return signed infinity. Input interprets simultaneous component
extrema as infinity while keeping neighboring values finite.

Run in the project Nix shell with the pinned PostgreSQL 18.7 build.

```sh
cargo build --bin squeal && python3 tests/interval_parts.py
make lint
```

All 51 comparisons matched, including the unchanged extraction block,
negative quarters, epoch overflow, the largest finite intervals, both
infinities, NULL and unsupported units. Both Rust 1.86 and 1.99.1 passed
strict lint. The unchanged interval file still fails at the dynamic
PL/pgSQL function used for arithmetic and error handling. These comparisons
do not establish support for every unit alias or date_trunc.
