# Array binary coercion

After create_index the opr_sanity check visits polymorphic array keys.
The native binary coercion export now recognizes the array subscript
handler, registered arrays and array domains. The corresponding non-array
pseudo-types use the complement. Composite and enum polymorphic targets
remain unsupported.

From nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal
bash scripts/index-prerequisites.sh target/debug/squeal opr_sanity
python3 tests/array_coercion.py && python3 tests/regress_module.py && make lint
```

All three unchanged files matched in a fresh database, including
opr_sanity after create_index. PostgreSQL 18.7 also matched all 40
coercion checks and 95 existing regression module observations. This
reversed-order check is additional coverage outside the pinned schedule.
