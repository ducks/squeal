# Attribute statistics arguments

The validator accepts evaluated name/value pairs for restore and four
ordered arguments for clear. It preserves the latest correctly typed
non-null value for each case-insensitive key and skips version. Unknown
names and type mismatches emit 01000 warnings and set success to false.

Restore requires the schema and relation before lookup. PostgreSQL resolves
the relation before checking whether the caller supplied exactly one of
attname and attnum. It checks inherited after resolving the column.
Clear requires all four arguments before lookup.

Lint and five focused Rust tests passed. They cover required arguments, deferred
column checks, typed arrays, partial updates and malformed argument lists.

The PostgreSQL 18.7 probe below confirmed the ordering and SQLSTATEs for
malformed pairs, wrong types, missing names and missing relations. A bad
second NULL_FRAC produced a warning and left the earlier value of 0.5 intact.
These checks establish argument handling only. The caller handles column
resolution, paired statistics, array contents and catalog updates.
This slice earns no additional upstream pass.

```sh
TMPDIR=/tmp nix-shell --run 'cargo test --bin squeal attribute_args && make lint'
```

Run the reference probe inside nix-shell with the pinned PostgreSQL build.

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
            base = "'schemaname','public','relname','example'"
            query(client, "CREATE TABLE example(i integer)")
            for arg in ["'schema'", "NULL,1", "1,1", "'name',1", "'relname',3", "",
                        "'schemaname','public','relname','missing'",
                        base, base + ",'attnum',1", base + ",'attnum',1::smallint",
                        base + ",'attname','i','inherited',false,'most_common_freqs','{}'::text",
                        base + ",'attname','i','inherited',false,'null_frac',0.5::real,'NULL_FRAC',1"]:
                events = query(client, 'SELECT pg_restore_attribute_stats(' + arg + ')')
                print([(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] in 'EN'])
            print(query(client, "SELECT null_frac FROM pg_stats WHERE tablename='example'")[-3])
    finally:
        pg.kill()
PY
```
