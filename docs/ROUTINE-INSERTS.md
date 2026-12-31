# PL/pgSQL functions with INSERT blocks

A direct simple-query `SELECT populate()` can invoke a volatile, no-argument
PL/pgSQL function returning void. Its BEGIN/END block can contain up to 256
ordinary INSERT VALUES commands. The parser checks the block at definition
time. The session resolves the target tables when the function is called,
so they can be created after the function.

The call uses a single transaction. Each INSERT follows the usual path through
defaults, constraints, and sequence allocation. A failed call rolls back its
row writes, while ordinary sequence allocations stay consumed. PL/pgSQL
returns an empty void value. The existing SQL CREATE TABLE AS path still
returns a null void result.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/routine_inserts.py && python3 tests/ctas_functions.py && make lint'
```

Lint passed. Squeal matched PostgreSQL 18.7 on 26 observations of INSERT blocks and
17 observations of existing utility functions. It exercises late table
creation, duplicate keys in a later command, foreign keys, savepoints, full
rollback, and reusing stored functions after restarting Squeal.

The helper shape comes from truncate.sql. The differential tests do not
count as an upstream file pass. Arguments, variables, RETURNING, arbitrary
nested calls, and combining INSERT with other PL/pgSQL statements remain
outside this implementation. Calls use the existing public search path and
default role restrictions. Cross-session isolation and crash safety require
separate testing.
