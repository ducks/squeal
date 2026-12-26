# Discourse boot connection replay

These are the original 011b113 measurements. See [type discovery](TYPE-DISCOVERY.md) for subsequent runs.

After a fresh release import and process restart, the harness scanned each
table with SELECT 1 and compared the number of returned rows to the source
COPY block. All 401 live counts matched, including empty tables, for 6,302
rows. The Ruby PostgreSQL adapter found site_settings, schema_migrations,
themes and flags, rejected an absent table, and read 2,608 distinct migration
versions and eight typed flag records.

The harness sends the 25 simple Query messages of the first [captured
connection](DISCOURSE-CAPTURE.md) in order on a single socket. It compares
ordered text DataRow bodies including NULLs, and command tags. It excludes
startup, timing, parameter status and RowDescription provenance. The pinned
trace contains only SET, SHOW and SELECT. The [source dump](FOREIGN-KEYS.md)
is a post-request snapshot.

All 25 messages executed. **21 matched**. The previous engine stopped at
message 10 with 42P01 for pg_class. Relation discovery now matches, as do
settings reads, both migration scans, theme reads and the final flags query.
Four catalog results remain different.

| Trace line | Discovery query | Squeal rows | PostgreSQL rows |
| ---: | --- | ---: | ---: |
| 55 | Type names | 22 | 38 |
| 102 | Range, enum and domain types | 3 | 13 |
| 124 | Types by element OID | 7 | 58 |
| 228 | Type input functions joined to pg_proc | 0 | 1,441 |

Squeal exposes a bounded type inventory. Its pg_proc currently lists stored
trigger routines, leaving the input-function join empty. This is a remaining
compatibility gap. The other seven connections, Rails boot and HTTP requests
remain unqualified. The upstream regression schedule was not rerun.

## Relation discovery

pg_class reports oid, relname, relnamespace and relkind for public tables,
indexes (including primary keys), sequences and views, plus seven supported
system relations. It uses the same identities as regclass. DDL invalidates
the derived rows. Portal snapshots retain and charge the relation listing
at bind time. The catalog name is now reserved, so a store containing a
conflicting public pg_class cannot load.

current_schemas(boolean) returns name[] for the supported public and empty
search paths, optionally including pg_catalog. The function is excluded
from immutable index predicates. The live catalog suite compares 54
observations per configuration, including text and binary prepared calls,
transaction rollback, table replacement and restart with both WAL layouts.

## Reproduce

From the project Nix shell with the local synthetic capture and pinned
reference installation available, run

```sh
make lint test test-pg-class test-wire test-extended-wire test-named-wire
make test-storage
make test-sql
~/discourse/bin/discourse-env make test-activerecord
cargo build --release --bin squeal
~/discourse/bin/discourse-env python3 tests/discourse_boot.py --active-record
```

The last command exits nonzero while any captured result differs. Omit
`--active-record` to run only the import, restart, table scans and wire
replay without Ruby. The [milestone report](../evidence/milestones/011b113-discourse-boot-replay.json)
retains the digests and differing command tags.

Lint, 407 Rust tests, 22 Python tests, 55 wire tests and 203 storage tests
passed. Six Rust tests were ignored. The ActiveRecord operations suite
matched the reference. The SQL differential suite matched 2,074 statements
with known differences in constant cast and varchar error timing and
folded COALESCE metadata.
