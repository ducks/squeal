# Polymorphic range coercibility

The binary_coercible export now checks built-in and user-defined ranges
and multiranges for the corresponding anyrange and anymultirange targets,
including the anycompatible variants. Other unsupported polymorphic
targets still raise explicit errors. This only concerns the regression
module's coercibility test and does not add general polymorphic calls.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/regress_module.py && python3 tests/vector_expansion.py
make lint
```

All 95 regression module observations and 19 vector expansion checks
matched PostgreSQL 18.7. The new probes cover the six built-in range
families, a user-defined pair, a scalar and an array of ranges.
