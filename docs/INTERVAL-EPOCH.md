# Post ages

Subtracting timestamps produces an interval. Mixed timestamp and timestamptz
operands use the session time zone to resolve the local time. EXTRACT(EPOCH
FROM interval) returns numeric seconds at scale six. Numeric division by a
signed integer uses decimal long division and the PostgreSQL base-10000
scale estimate. The existing numeric cast rounds half days away from zero.

This slice covers finite epoch results, UTC and America/Los_Angeles within
the supported timestamp ranges. Other extraction fields, integer division
and numeric divisors remain unsupported.

Run in the Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
make lint test
cargo build --bin squeal && python3 tests/epoch_interval.py
```

The 30 comparisons covered fractional seconds, NULLs, both signs, a daylight
saving transition, calendar intervals, prepared binary output and the
transaction clock. For constant errors we compare SQLSTATE only. PostgreSQL
can fail before RowDescription while Squeal evaluates during execution.

With the [restored development forum](TAG-VISIBILITY.md), GET /latest.json
returned 200. GET /t/5.json passed the post age query and reached a suggested
topics query that required ORDER BY RANDOM().
The [random ordering slice](RANDOM-ORDER.md) subsequently handled that query.
