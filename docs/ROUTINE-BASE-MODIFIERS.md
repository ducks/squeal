# Routine type modifiers

When parsing a function parameter or result, the parser distinguishes an
unfinished shell from a completed type without a modifier input function.
A legal numeric modifier is checked before resolving the routine signature.
The declared modifier does not create a new overload.

Use a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo build --bin squeal
python3 tests/routine_base_modifiers.py
python3 tests/implicit_shell.py
python3 tests/base_typmods.py
make lint
```

PostgreSQL 18.7 matched nine diagnostic observations including SQLSTATE
and error position, 12 implicit shell checks and 14 base modifier checks per
WAL layout. Adding modifier handlers to existing types remains open.
