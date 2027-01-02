# Aggregate series values inside SQL routines

A single array_agg over generate_series can project expressions and
routine calls, optionally casting the resulting array. The existing
series executor enforces row bounds and the array has a byte budget.
Empty input returns SQL NULL. Grouped or filtered SELECTs and ordered
aggregates remain unsupported in scalar SQL routines.

Both WAL layouts matched all 7 live PostgreSQL observations, covering
empty inputs, argument bounds, descending series and a nested SQL call.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/series_array_routine.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
