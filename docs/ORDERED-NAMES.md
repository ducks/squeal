# Collect ordered name arrays over catalog joins

Both WAL layouts matched seven PostgreSQL observations for ordered
name arrays using attribute position and per-row ordinality over
unnested statistics vectors. Names use the existing bytewise ordering
and typed array storage. Locale-specific aggregate ordering is outside
this slice.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/ordered_names.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
