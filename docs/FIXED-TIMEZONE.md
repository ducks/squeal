# Fixed session offsets

Slice 419 accepts numeric hours with an absolute displacement below 16 hours.
Fractional hours truncate to whole seconds. SHOW and current_setting expose
the PostgreSQL POSIX spelling and accept it again on reset. Fixed offsets
apply year-round. Named zone support remains UTC and America/Los_Angeles.
Other offsets and arbitrary POSIX rules remain unsupported.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/fixed_timezone.py'
TMPDIR=/tmp nix-shell --run 'make lint && python3 tests/time_zones.py && python3 tests/timezone_views.py && python3 tests/settings_wire.py'
```

All 74 fixed zone, 49 conversion, 94 zone view and 19 settings checks passed.
The fixed zone checks include both unchanged tstzrange statements. Other
range features still differ, so these comparisons add no whole-file credit.
