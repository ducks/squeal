# Relation statistics arguments

The validator accepts typed restore pairs and two positional text arguments
for clear. PostgreSQL 18.7 compares keys without regard to case, skips NULL
values, ignores version and uses the last well-typed non-null value for
each field. Unknown fields and type mismatches generate warnings and set
the result to false while preserving valid values. Tuple counts below -1
or outside the finite range also produce a warning and leave that field
unchanged. Clear resets page counts to zero and tuple count to -1.

The PostgreSQL 18.7 reference server returned XX000 for malformed pairs,
01000 for unknown keys or wrong value types, 22023 for missing required
arguments and 42883 for an empty call. Five focused Rust tests passed and lint passed. These checks cover
validation in isolation. Execution, permissions, locking, catalog persistence
and attribute statistics remain separate. No upstream file pass is claimed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo test --bin squeal restore_args && make lint'
```

Reference diagnostic probe, run inside nix-shell with the pinned server built.

```sh
PYTHONPATH=tests python3 - <<'PY'
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from transaction_timeout_reference import Client, query, reference

with TemporaryDirectory() as tmp:
    pg = reference(Path(tmp))
    try:
        with closing(Client(pg.port)) as client:
            for arg in ["'schema'", "NULL,1", "1,1", "'name',1", "'relname',3", ""]:
                events = query(client, 'SELECT pg_restore_relation_stats(' + arg + ')')
                print([(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] in 'EN'])
    finally:
        pg.kill()
PY
```
