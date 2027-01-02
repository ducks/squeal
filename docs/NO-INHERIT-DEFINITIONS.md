# Preserve NO INHERIT constraint declarations through LIKE

Keep named and unnamed CHECK and NOT NULL restrictions local when
NO INHERIT is specified. LIKE copies the property, and declarative
partition parents reject these constraints. ALTER CONSTRAINT changes
are outside this slice.

Both WAL layouts matched 13 live PostgreSQL observations including
constraint checks and the errors for unsupported partition parents.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/no_inherit_definitions.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
