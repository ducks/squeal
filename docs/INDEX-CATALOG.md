# Index catalog and primary key discovery

Slices 011b124 through 011b127 support the PostgreSQL adapter's
[primary key query](../tests/index_catalog.py). It joins pg_index to
pg_attribute on relation ID and attribute membership, then orders the
names by their positions in the key.

## Scope

pg_index (2610) exposes the primary, unique, ordinary btree, GIN and BRIN
indexes of user tables. indexrelid and indrelid come from the durable
relation registry. indkey is a zero-based int2vector of one-based column
numbers. Expression slots contain zero. INCLUDE columns follow the keys
and count toward indnatts but not indnkeyatts. The catalog reports
indisprimary, indisunique and indnullsnotdistinct. Published indexes are
live, ready and valid. Squeal has no concurrent build states.

DDL and identity remapping invalidate the derived rows. Portals retain
and charge the same snapshots as [column discovery](COLUMN-CATALOGS.md).
System indexes, operator class vectors, index expression trees, partial
predicate deparsing and index attribute rows remain outside this slice.

[Scalar comparisons](SCALAR-ARRAY-COMPARISONS.md) and
[array_position](ARRAY-POSITION.md) now accept catalog vectors. The
[bounded membership join](JOINS.md) handles the restored schema without
raising the limit on examined rows. Binary vector input remains open.

## Evidence

Run from the project Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
make lint test test-index-catalog
make test-column-catalogs test-pg-class test-type-discovery
make test-sql test-storage
cargo build --release --bin squeal
~/discourse/bin/discourse-env python3 tests/discourse_boot.py --active-record
```

The focused probes checked 67 catalog vector observations, 30 position
observations and 33 index observations per WAL layout. The position probe
records a known difference in the error phase for multidimensional input.
The index tests cover a composite key in reverse table order, rollback,
replacement, restart and named extended execution. All 2,074 differential
statements and 203 storage tests passed.

The [fresh restore](../evidence/milestones/011b127-index-catalog.json)
verified 6,302 rows and 3,716 column names after restart. ActiveRecord
8.1.4.1 returned the expected keys on 379 tables and empty lists on the
remaining 22. The harness derives the ordered keys independently from
the pinned dump. The last command still exits 1 for four existing type
inventory differences across 25 executed queries. The adapter still
treats embeddings as String.

## Development request

An isolated probe loaded Discourse 4b36feff16f with the installed Ruby
and JavaScript dependencies from the newer checkout (1ba0d19590d),
plugins disabled, libvips on the worker library path, Redis 7.2.11 and
a disposable copy of the restored store. The initial request needed
the asset processor built with pnpm 12.11.2. With those dependencies
available, loading config/environment completed and SELECT 1 returned 1.
The raw connection port matched the disposable Squeal listener.

A Rack mock GET of /latest.json reached ListController#latest. Theme,
category, topic, user and post reads succeeded. The request returned
HTTP 500 with PG::FeatureNotSupported for IN subqueries while counting
tags. That query includes nested IN and NOT IN, UNION, GROUP BY and SUM.
The original dependency locks, plugins and a successful HTTP response
remain unverified.

The later [tag query tests](TAG-COUNTS.md) verify UNION, GROUP BY and
integer SUM independently of the remaining subqueries.
