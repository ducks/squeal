# Bind inherited CHECK and stored generated expressions by column name

Resolve inherited expressions against the final merged definition.
Inherited CHECK identities carry conislocal=false and copied
defaults receive fresh object identifiers. Repeated inherited CHECK
names, ordinary inherited defaults, unvalidated constraints and
locally redeclared generated columns remain unsupported.

Both WAL layouts matched 15 live PostgreSQL observations including
constraint failures and generated values after slot reordering.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/inherited_definitions.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
