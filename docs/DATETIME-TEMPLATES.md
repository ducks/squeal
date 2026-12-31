# Date and timestamp input templates

The two-argument to_timestamp and to_date functions share a parser with the
field vocabulary used by to_char. It resolves calendar and ISO week fields,
applies explicit offsets or the session zone and checks ranges before
constructing native values. The one-argument Unix epoch conversion retains
its existing path. SHOW TIME ZONE uses the session setting.

Run in nix-shell from the repository root.

```sh
cargo build --bin squeal
python3 tests/datetime_templates.py
make lint
```

All 149 observations matched PostgreSQL 18.7, including the 141 input
template statements in horology, SQLSTATEs, details and hints. All six
prerequisite files passed. The final RESET TIME ZONE statement and earlier
literal, arithmetic and DateStyle sections require the parallel branches.

Coverage is limited to English names, the supported time-zone inventory
and the exercised template conventions. Locale-specific translations and
unusual combinations of conflicting fields need additional coverage.
