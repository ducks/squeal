# Pending temporary creation namespace

A direct current_schema projection with pg_temp first in the explicit
search path can initialize a session namespace. Its name uses the local
namespace identity. If initialization occurs in an explicit transaction,
PREPARE TRANSACTION reports the temporary access error and rolls back.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/local_schema.py
python3 tests/temp_path_order.py
make lint
```

Both WAL layouts matched 22 schema and 52 temporary path observations
against PostgreSQL 18.7. Tests check the namespace prefix instead of
assuming equal backend identifiers. Initialization inside queries
with FROM, subqueries and current_schemas array expansion remain open.
Lint passed.
