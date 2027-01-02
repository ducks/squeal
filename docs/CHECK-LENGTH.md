# Enforce immutable text and bytea length checks

Direct length calls on text and bytea columns now participate
in CHECK binding, memory accounting and constraint rendering.
Other scalar functions retain the existing restrictions.

Both WAL layouts matched 9 PostgreSQL observations including
multibyte text length, bytea length and copied constraints.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/check_length.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
