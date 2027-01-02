# Composite version mismatch policy

Slice 1162 honors the error, warn and disabled modes for direct composite
records fetched with older attribute generations. Warning and disabled
reads require the original field types to match the current descriptor
prefix. Physically incompatible field types fail explicitly. The setting
uses transaction and role checks. Tests cover local changes, rollback,
reset, warnings with hints and rejection of changes by a non-superuser.

The 23 policy comparisons, 24 attribute change comparisons on each storage
layout and 27 held cursor comparisons matched PostgreSQL.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/composite_mismatch.py
python3 tests/composite_change.py
python3 tests/held_cursors.py
make lint
```

These checks cover a subset of attribute_version behavior. The full upstream
file remains unqualified.

## Integrated replay

The PostgreSQL reference run `index-audit-wy3ImV` passed both files.
Squeal run `index-audit-nPQDC2` used 01d9ec64 with slices 1160 and
1161 merged and this slice's SQL changes applied. This includes the
bytea and zero-width fields from 1157 and 1159. Setup passed and
`attribute_version` failed. The mismatch policy section matched,
as did adding a field to a zero-width composite. Remaining differences
include the unversioned tuple helper, PL/pgSQL catalog functions,
self-referential partition and default expressions and alteration of
registered table row types.

Run these commands in the same environment on the integrated tree.

```sh
cargo build --bin squeal
bash scripts/index-prerequisites.sh reference test_setup attribute_version
bash scripts/index-prerequisites.sh target/debug/squeal test_setup attribute_version
```
