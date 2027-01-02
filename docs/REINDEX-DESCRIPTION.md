# Concurrent rebuild notices

Slice 1001 reports tables whose only indexes are invalid after the
per-index warnings. Eligible secondary indexes and TOAST indexes
suppress the empty candidate notice. Exclusion-index behavior is
unchanged. Physical concurrent builds remain outside this slice.

Nine new observations, ten existing notice checks and ten exclusion
checks per layout matched PostgreSQL. Lint and unit tests passed.
Replaying unchanged create_index.sql 1334–1352 matched all 48 lines
of create_index.out 3234–3281.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/reindex_description.py
python3 tests/reindex_messages.py
python3 tests/reindex_exclusion.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
