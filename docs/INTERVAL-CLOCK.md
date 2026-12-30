# Interval clock and calendar operations (463)

Time arithmetic wraps elapsed microseconds at midnight and preserves the
offset of a time with time zone. Date and timestamp arithmetic shifts
calendar fields before elapsed time. Zoned timestamps use the session
zone for calendar steps. Interval truncation checks the unit even for
infinite values. Converting an infinite interval to a clock raises 22008.

Run in the Nix shell after preparing PostgreSQL 18.7.

```sh
cargo build --bin squeal && python3 tests/interval_clock.py
make lint
```

All 173 comparisons matched, including signed infinities, month ends,
fractional precision, NULL, truncation errors and casts. The unchanged
interval file still differs at dynamic PL/pgSQL and CROSS JOIN. Tests use
UTC and fixed offsets. This coverage does not establish every transition
in named time zones or all historical unit aliases.
