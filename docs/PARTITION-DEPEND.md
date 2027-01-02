# Partition dependency catalog

Slice 858 derives namespace and partition key dependencies from table metadata. Attached ordered indexes expose column dependencies, their primary link to the parent index and the secondary link to the owning relation. The statement catalog supplies the physical column numbers and names used by pg_describe_object.

All 15 observations matched PostgreSQL 18.7 for a three-level tree before and after concurrent index and table rebuilds. The operator, cast and base type checks also passed. The index edges currently cover ordinary ordered indexes and their direct attributes. Constraint-owned indexes, expression references and non-B-tree methods require additional coverage.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/partition_depend.py
python3 tests/operator_ddl.py
python3 tests/create_cast.py
python3 tests/base_int_storage.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.

Lint passed. The initial unit run on the pre-896 base reported the
two integer group budget test failures addressed separately in
98bd78db. Rerun the suite with that correction included.
