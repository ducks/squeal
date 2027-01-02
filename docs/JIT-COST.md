# JIT threshold preference

The interpreter stores jit_above_cost as a session preference. Values
range from -1 through the largest finite double and default to 100000.
SHOW formats the setting with six significant digits. SET LOCAL, reset
and rollback follow the ordinary settings lifecycle. Squeal has no JIT
provider and never compiles query expressions. This slice adds no JIT
execution or performance claim.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/jit_cost.py
make lint
```

Lint passed and 23 session state observations matched PostgreSQL 18.7.
The unchanged select_distinct still needs additional table plans.
