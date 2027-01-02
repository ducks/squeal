# Bind registered box classes to GiST index storage

The native GiST implementation resolves a registered box class, records its method OID and reports the class and method in catalog projections. Searches and IS NULL use the existing spatial tree. K-nearest searches remain ineligible without distance support. DROP RESTRICT checks index dependencies. Both WAL layouts matched 20 observations across restart. Custom classes are restricted to a single box key and the native search strategies.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gist_alias.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
