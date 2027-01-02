# Follow heap method changes in TOAST catalog entries

TOAST heap metadata inherits the storage method of the owning heap, including after ALTER TABLE. The TOAST index retains its independent B-tree identity. Both WAL layouts matched seven observations across restart. This covers catalog metadata and native heap aliases only.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/toast_method.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
