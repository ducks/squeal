# Ranges over integer domains

The registry preserves the int4 domain identity as the range subtype, checks
it on recovery and reports it through pg_range. DROP DOMAIN RESTRICT reports
the dependent type. CASCADE drops dependent ranges with notices, subject to
the existing checks for other dependencies. A further cascade through table
columns remains unsupported, as do constraints on scalar int4 domains.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/domain_range_subtype.py'
TMPDIR=/tmp nix-shell --run 'make lint && python3 tests/user_ranges.py && python3 tests/range_domains.py'
```

All 19 subtype observations matched PostgreSQL 18.7, including both domain
drops from rangetypes.sql, rollback of a cascade and a table read after restart.
The range script still needs other features for whole-file credit.
