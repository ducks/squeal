# Explicit search order for temporary tables

When public precedes pg_temp, an existing public table takes precedence
over a session table. If the public table disappears, the temporary
table is visible. Putting pg_temp first selects local creation and
resolution. Explicit qualifiers still control lookup.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/temp_path_order.py
python3 tests/prepared_path.py
make lint
```

PostgreSQL 18.7 matched 52 observations per WAL layout and 28 prepared
path checks. Lint passed. The scope is ordinary relations on the two
supported lists. Temporary function lookup, temporary domains and
reporting the physical temporary namespace remain separate work.
