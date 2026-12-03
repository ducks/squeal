# Qualified reference restore

011b2 completed using the existing isolated `squeal-capture-20261202` dv container
and a newly created `squeal_capture_restore_20261203` database. The input was the
unchanged post-request dump from 011a. No application code was loaded against the
restored database, and the original capture database was not used as the target.

The single-transaction restore succeeded with `ON_ERROR_STOP=1`. A subsequent
`pg_dump --no-owner --no-acl` matches the original byte-for-byte after removing
exactly one matching randomized `\restrict`/`\unrestrict` pair from each file.
No SQL, row ordering, sequence values, constraints, indexes or trigger definitions
were normalized. This establishes the logical state represented by this dump;
physical layout, runtime object OIDs, statistics and discarded owner/ACL metadata
are not covered. The original dump itself excluded ownership and ACLs.

All 401 live table counts match the dump, including empty tables: 6,302 rows.
The snapshot retains six stylesheet-cache rows. It is explicitly the
**post-request snapshot**, not a reconstruction of the earlier cold-cache state.
Application Redis/cache state is not restored or qualified by this SQL check.

## Measured dependencies

The server and pg_dump are PostgreSQL 18.7, Debian `18.7-1.pgdg13+5`.
Installed extensions: hstore 1.8, pg_trgm 1.6, unaccent 1.1, vector 0.8.7 and
the default plpgsql 1.0. The dump requests four extensions; plpgsql is supplied
by the template database. No extension code was substituted or ignored.

A read-only repeatable-read catalog inspection records 3,716 columns with schema,
relation, ordinal, qualified type name, declared typmod, NOT NULL, identity,
generated flag and default expression. Raw pg string encodings are documented
in the manifest. The leading type counts are:

| Type | Columns |
| --- | ---: |
| int4 | 1,039 |
| timestamp | 817 |
| varchar | 638 |
| int8 | 585 |
| bool | 260 |
| text | 136 |
| jsonb | 63 |
| float8 | 33 |
| int2 | 29 |
| date | 28 |

The remainder includes arrays, inet, json, numeric, tsvector, uuid, bytea,
int4range, two enum types and three halfvec columns supplied by vector. No table
column directly has hstore type; that does not establish that the extension is
unnecessary for application SQL or other schema objects. Runtime plugins remain
disabled in the earlier capture but their schema objects are present.

The image schema cache hash is
`9ae7f1ce7ce6c027e71b8f25256231560f8f70544c04f028a45d119bfefafec0`.
It was not consumed by this restore or manifest inspector. Application replay
must deliberately regenerate or qualify its schema cache against the restored
database, rather than infer compatibility from the dump comparison.

## Exact commands

All container operations used `~/discourse/dv/dv` with explicit name
`squeal-capture-20261202`. The container was started on host port 3060 and its
automatic Rails/Ember services stopped. No Sidekiq/Pitchfork processes remained
at completion. The restored database was created fresh, without dropping or
overwriting an existing database.

Inside that container via `dv run --name squeal-capture-20261202 -- ...`:

```sh
mkdir tmp/squeal_restore
createdb --template=template0 --locale=C --encoding=UTF8 squeal_capture_restore_20261203
psql -X --set=ON_ERROR_STOP=1 --single-transaction \
  -d squeal_capture_restore_20261203 -f tmp/squeal_capture/fixture.sql \
  > tmp/squeal_restore/restore.log 2>&1
pg_dump --no-owner --no-acl squeal_capture_restore_20261203 \
  > tmp/squeal_restore/restored.sql
bundle exec ruby tmp/squeal_restore/restored_manifest.rb \
  squeal_capture_restore_20261203 tmp/squeal_restore/manifest.json
```

Scripts and artifacts were transferred with `dv copy`. The Ruby manifest script
refuses databases outside the explicit restore namespace and versions other than
18.7. It records state, does not alter schema, and refuses to overwrite output.
The Python comparator also refuses output overwrite and detects mismatched
restriction tokens, modified SQL, changed data, changed sequence values and
missing/duplicate live table counts.

```sh
nix-shell --run 'python3 scripts/discourse_capture/qualify_restore.py \
  --source evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql \
  --restored evidence/runs/20261203-discourse-restore/restored.sql \
  --manifest evidence/runs/20261203-discourse-restore/manifest.json \
  --output evidence/runs/20261203-discourse-restore/qualification-with-counts.json'
nix-shell --run 'make test lint'
```

Raw evidence includes input/output hashes, complete dump comparison, live catalog
manifest and restore log. The milestone records compact results and hashes; raw
row contents remain ignored. Tests exercise actual PostgreSQL dump/restore plus
comparison failures. Squeal engine behavior and the upstream 2/235 score are
unchanged. The parent 011b application gate remains in progress.
Validation passed 98 Rust tests, 15 Python tests (nine snapshot/restore and six
spec checks), format checks, clippy and whitespace checks. The isolated container
was stopped through dv after copying the evidence.

Next is a bounded engine import slice using this column manifest. Varchar and
timestamp are major missing type families; schema qualification, defaults,
sequences, constraints and COPY still require genuine implementations. A valid
reference restore does not make those requirements optional.
