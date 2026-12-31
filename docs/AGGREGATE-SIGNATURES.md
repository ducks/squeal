# Aggregate signatures

The parser keeps the direct argument count and aggregate kind alongside the state type,
initial condition, space estimate, transition and final functions, parallel safety and
final function options. Identical variadic arguments on both sides of ORDER BY share
one catalog argument. Ordinary transition functions receive the state and aggregated
arguments. Final functions receive the state and direct arguments, plus the aggregated
arguments if FINALFUNC_EXTRA is set.

Run inside `nix-shell` from the repository root.

```sh
cargo test aggregate_signatures
cargo build --bin squeal
python3 tests/aggregate_ddl_errors.py
python3 tests/aggregate_ddl.py
make lint
```

Lint and the three unit tests passed, covering return types, options, signature identity,
renaming and serialization. The two wire comparisons matched PostgreSQL 18.7 on 22 DDL errors and 28 definition
diagnostics. The latter includes hypothetical argument mismatches, unsupported
variadic ordered-set types, invalid modification modes and strict final functions
with extra arguments.

This slice validates definitions and carries the parsed rename and comment data to
the execution layer. Registry changes, dependency tracking and execution of
user-defined aggregate calls require separate coverage.
