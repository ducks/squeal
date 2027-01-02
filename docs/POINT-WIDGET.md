# Point containment for the regression module

The strict point and widget function verifies the second argument's
layout and uses the geometric distance calculation. A point on the
boundary is outside. Operators resolve through the ordinary user
function registry, including shell links for commutators and negators.

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0 run

```sh
cargo build --bin squeal
python3 tests/point_widget.py
python3 tests/fixed_io.py
make lint
```

PostgreSQL 18.7 matched 11 containment observations and 21 fixed I/O
observations per WAL layout, including restart and NULL handling. Lint
passed. The upstream operator block now matches. The widget storage
codec retains rendered text, so comparisons close to a boundary beyond
six significant digits remain a precision gap. The full create_type
file still needs varchar-compatible types.
