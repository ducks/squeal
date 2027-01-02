# Retain constraint descriptions by object identity

COMMENT ON CONSTRAINT stores an optional description with the
constraint identity. pg_description reports the constraint object
and class. A resolved regclass constant compared with an OID can
now be deferred past an equijoin probe for the catalog lookup.
Unresolved or fallible casts still block that optimization.

Both WAL layouts matched 10 live PostgreSQL observations covering
creation, deletion, missing constraints and comments after restart.
Copying comments through LIKE remains separate.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/constraint_comments.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
