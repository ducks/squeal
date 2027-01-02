# Validate hash partition bounds during attachment

ATTACH PARTITION now accepts a modulus and remainder. It checks
existing rows before attaching the new child. The same layout
and hash key type restrictions apply as for CREATE PARTITION.

Both WAL layouts matched all 12 live PostgreSQL observations.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/attach_hash_bound.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
