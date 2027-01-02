# Default-free composite domains

Slice 1364 treats DEFAULT NULL on a composite domain as the absence of a
default and exposes typdefaultbin in pg_type. ALTER ATTRIBUTE accepts
RESTRICT and CASCADE when the change requires no propagation to typed
tables. A domain without checks or a stored expression may follow the
new descriptor. Stored columns and typed tables retain dependency checks.

Each layout matched 12 observations, including null catalog defaults,
ALTER TYPE in both directions, reads against the new descriptor and
restart. All 24 existing composite alteration checks matched per layout.
CASCADE changes to typed tables remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/domain_null.py
python3 tests/composite_change.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
