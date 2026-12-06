# Discourse logical import plan

011b1 audits the 2026-12-02 reference dump. This is a structural inventory, not a
restore pass or an application query replay. The parent 011b gate stays incomplete.

## Snapshot boundary

The retained post-request dump has 401 tables and 6,302 rows. All 401 table names
match the pre-request fixture manifest. Only `stylesheet_cache` has a different
count: four before requests, six in the snapshot. That agrees with the two
successful cache INSERTs in the trace. Count agreement does not prove that other
row values were unchanged; no pre-request row hashes were captured.

58 tables contain rows and 343 are empty. Empty tables still have schema and may
be queried. Do not omit them to fit Squeal's current 128-table limit.

Correction to the original capture description: `LOAD_PLUGINS=0` and an empty
`Discourse.plugins` establish the loaded runtime plugin set, not a core-only
schema. The dump includes `ad_plugin_house_ads`, AI tables, voting trigger
functions and the vector extension. The 401-table number describes this exact
snapshot, not a measured minimum core requirement. Do not silently remove those
objects or claim every one is necessary for anonymous core browsing.

The default pg_dump annotations enumerate these objects:

| Object | Count |
| --- | ---: |
| Tables / table-data sections | 401 / 401 |
| Sequences / sequence values | 367 / 367 |
| Separately emitted column-default objects | 366 |
| Constraints / foreign keys | 379 / 32 |
| Indexes | 904 |
| Functions / triggers | 8 / 5 |
| Enum types / views | 2 / 1 |
| Explicit schemas / extensions | 1 / 4 |

The restored column manifest actually has 1,073 defaults, including inline
defaults absent from the object annotations. See the [dependency audit](ARRAY-IMPORT-PLAN.md).
Extensions are hstore, pg_trgm, unaccent and vector. These counts come from dump
annotations; they do not establish executable support or replace SQL parsing.
The full dump hash and per-table raw COPY hashes are retained in the raw audit.
Raw data hashes include row order, preserve duplicates and exclude COPY headers
and terminators. They are not order-independent logical checksums.

## Audit commands and evidence

```sh
nix-shell --run 'python3 scripts/discourse_capture/snapshot.py \
  --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql \
  --manifest evidence/runs/20261202-discourse-capture/squeal_capture/fixture.json \
  --output evidence/runs/20261202-discourse-capture/snapshot-inventory.json'
nix-shell --run 'python3 -m unittest discover -s tests -p test_discourse_snapshot.py -v'
nix-shell --run 'make test lint'
```

The audit intentionally exits **1** when counts or table sets differ. For this
snapshot it saves the stylesheet delta, rather than declaring an exact seed
match. It refuses to overwrite output. Six tests pass, including a dump generated
by the pinned real PostgreSQL server. Test cases cover SQL-looking row values,
NULL and escaped text, UTF-8, quoted identifiers, empty tables, truncated blocks,
wrong field counts, duplicate relations and unsupported COPY headers.
The full check passed 98 Rust tests, 12 Python tests (six snapshot checks and six
spec checks), format checking, clippy and whitespace checks. No engine code
changed and the whole upstream suite was not rerun for this audit.

This tool only accepts pg_dump's default one-line qualified COPY headers and LF
text data. It is not a general SQL parser, does not decode fields or validate
types, and must not be used to execute untrusted dumps. Binary/CSV formats,
multiline identifiers, alternate COPY options and non-public manifest tables
need explicit support. Schema annotations are descriptive, not trusted SQL
semantics. Structural validity does not establish restore validity.

The existing capture container remains stopped. No application container or
database was modified by this audit. A read-only dv copy of its structure.sql
was unavailable while stopped; conclusions above rely on the retained dump,
not a newly inspected image schema file.

## Ordered implementation gates

1. **Qualify restoration on PostgreSQL.** Restore the immutable dump into a fresh
   isolated reference database through dv, with required extension versions
   recorded. Validate all tables, column types, constraints, sequence states and
   row contents. Inventory dependencies on hstore/vector and schema-cache state.
   Choose the retained post-request snapshot as a named warm-cache baseline, or
   create a new pre-request snapshot and recapture. Never delete the two cache
   rows and call the result the original snapshot.
2. **Define a faithful import interface.** Raw pg_dump is not currently supported
   by Squeal: custom schemas, defaults, sequences, constraints, many types and
   extension objects are missing. Implement generic pieces in separately tested
   slices. If a logical exporter replaces pg_dump, record every adaptation and
   preserve schema semantics as well as data. Unsupported objects must block or
   be explicitly separated into a different fixture, not ignored as successful.
3. **Implement type and schema foundations from the inventory.** Start with a
   typed column/constraint manifest from the restored reference. Rank missing
   varchar, int2, date/timestamp, float8, bytea, arrays and jsonb by actual columns
   and captured results. Schema qualification, defaults/sequences and bounded
   COPY ingestion need their own SQL/protocol/atomicity tests. Revisit the table
   resource bound with memory evidence before changing it.
4. **Replay original queries with an explicit session model.** The existing
   summary is frequency-sorted, not a replay stream. Preserve per-connection
   order, SET state, transactions and original SQL. Regenerate catalog-dependent
   OIDs through actual adapter discovery after restore; numeric OIDs embedded in
   the old capture are not portable identities. Preserve writes and independently
   obtain expected rows, metadata and errors against the same snapshot. No
   parameter formats were observed in this capture, so do not invent bindings.
5. **Boot the actual application on Squeal.** Only after import/replay succeeds,
   rerun public/private endpoint controls and restart/recovery. Keep browser
   behavior separate from the existing HTTP checks. Squeal's unchanged upstream
   score remains 2/235 until whole upstream tests actually pass.

Follow-up: [011b2 reference restore](DISCOURSE-RESTORE.md) is qualified, with a
strict dump round trip, all 401 live row counts matching and a 3,716-column
manifest. Engine slices implement [smallint](SMALLINT.md), [varchar](VARCHAR.md),
and [timestamp](TIMESTAMP.md). [Float8](FLOAT8.md) covers the retained snapshot's
49 non-NULL double precision values, including posts and topics.
[Relation qualification](RELATION-NAMESPACES.md) adds public and pg_catalog
resolution. [Text COPY](COPY-TEXT.md) adds bounded atomic ingestion for supported
column types. Custom schemas, defaults, sequences and constraints remain open.
[Bytea](BYTEA.md) now preserves binary values returned by the captured workload,
including binary parameters, text encodings and durable storage.
[Date](DATE.md) covers the 28 date columns with its full independent range,
date/timestamp conversions, COPY, adapter decoding and recovery.
[Inet](INET.md) adds the address type returned by the captured workload,
including real adapter decoding and prefix-aware ordering.
[JSON](JSON.md) adds validated original-text values for json columns. JSONB and
its distinct numeric normalization and operator semantics remain separate gaps.
[Typed arrays](ARRAYS.md) implement the five element types used by the retained
schema's 40 array columns. Defaults, sequence behavior and constraints still need
their own schema/execution slices before those declarations can be imported.

The demo target is a small default forum without optional plugins. A fresh core
fixture must be explicitly named and captured separately from the retained
401-table baseline. Disabling plugin loading alone does not establish a clean
core schema: migrations must start without loading a plugin-bearing structure
dump. Preserve and qualify the new schema and workload before using them to
reprioritize import gaps.
