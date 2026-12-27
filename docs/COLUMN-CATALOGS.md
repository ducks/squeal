# Column discovery

Slices 011b118 through 011b123 implement the column lookup used by the
PostgreSQL adapter. The exact four-way join lives in
[the regression test](../tests/column_catalogs.py). It uses ordinary
[composite joins](JOINS.md), [type and collation metadata](TYPE-CATALOGS.md),
[column functions](COLUMN-FUNCTIONS.md), [default expressions](DEFAULT-EXPRESSIONS.md)
and the [identifier length setting](IDENTIFIER-LENGTH.md).

## Scope

* pg_attribute (1249) exposes positive attributes of user tables and
  views in stored column order. It reports relation and type OIDs, name,
  attribute number, length, modifier, array dimension, nullability,
  default presence, collation, identity, generated and dropped flags.
  Supported columns have no identity, generation or dropped-column state.
  Squeal only retains a single array dimension in type descriptors.
* pg_attrdef (2604) exposes adrelid, adnum and adbin for stored defaults
  other than direct NULL constants. Its pg_node_tree payload carries
  deparsed SQL for pg_get_expr. Raw PostgreSQL expression trees, default
  object OIDs, system attributes and index columns remain outside this
  projection.
* Each catalog materializes on first use within the current catalog
  version, bounded by 10,000 rows and 32 MiB of values per relation.
  DDL and relation ID remapping invalidate derived rows. Portals retain
  and charge the referenced catalog snapshot even if the query selects
  no user table. Recovery rebuilds both catalogs from durable metadata.

## Verification

Run in the Nix shell using Rust 1.86 and the pinned PostgreSQL 18.7 build.

```sh
make lint test test-column-catalogs
make test-sql test-storage
make test-wire test-extended-wire test-named-wire test-pg-class test-type-discovery
~/discourse/bin/discourse-env make test-activerecord
cargo build --release --bin squeal
~/discourse/bin/discourse-env python3 tests/discourse_boot.py --active-record
```

The focused tests matched 13 collation comparisons across 107 built-in
types, 59 function comparisons and 34 column observations per WAL layout.
They cover simple and extended queries, comments, typmods, arrays,
primary keys, defaults, rollback, restart and replacement of a table.
The SQL differential suite matched 2,074 statements. All 203 storage
and 55 wire tests passed.

## Application check

The adapter checks the ordered column names of every public table against
the unchanged COPY headers. It also verifies the serial ID, defaults,
nullability and varchar length on themes and post_action_types. The
restored schema has 401 tables and 3,716 columns. ActiveRecord warns that
it maps the unrecognized embeddings type to String.

The [fresh import and restart](../evidence/milestones/011b122-column-catalogs.json)
verified all 401 row counts totaling 6,302 rows. The adapter read 2,608
distinct migrations and eight flags. All 25 captured queries executed.
The final command exits 1 because four type inventories still differ.
Live element discovery returns 55 of 58 names, missing the two restored
enum arrays and the hstore array.

A separate development initialization probe used the captured Discourse
source at 4b36feff16f with the installed Gemfile and lock from 1ba0d19590d
(ActiveRecord 8.1.4.1), libvips library path forwarded to the worker,
plugins disabled, isolated Redis 7.2.11 and a disposable copy of the
restored store. Loading config/environment progressed past column
discovery. The flags initializer stopped at primary key discovery with
SQLSTATE 42P01 for pg_index. The query also needs ANY over indkey and
array_position to preserve key order. This probe did not reach an HTTP
request or verify a boot with the original locked gems.

The later [index catalog probe](INDEX-CATALOG.md) passed initialization
and reached the tag query in ListController.
