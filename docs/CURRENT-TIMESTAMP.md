# Transaction timestamps and stored defaults

CURRENT_TIMESTAMP, CURRENT_TIMESTAMP(0..6), now() and pg_catalog.now() return
timestamptz from the existing transaction epoch. Evaluation never samples a new
wall clock per row. Named prepared statements use the executing transaction's
epoch when reused after Sync; an explicit BEGIN retains its epoch across requests.
Precision rounds the instant and is reflected in wire metadata.

CREATE TABLE and ALTER COLUMN SET DEFAULT preserve a validated clock expression,
not the DDL-time value. INSERT and omitted COPY columns evaluate it in the current
transaction. Casts to timestamp or text use the execution session's timezone.
Literal timestamptz defaults instead resolve input in the definition-time zone;
NULL defaults are also supported. Both storage formats preserve these distinctions
through WAL replay and checkpoints. Invalid source/type/value/precision/sequence
metadata fails recovery even when record checksums are valid.

## Qualification

Against independent PostgreSQL 18.7 and Squeal processes, 1,730 SQL statements
match exactly. Clock checks include 41 exact protocol conversations plus binary
clock bounds, stable transaction epochs, prepared reuse, COPY/default timing and
error SQLSTATEs. The updated timestamptz checks include 177 exact conversations
and seven error-phase checks. Absolute timestamps from independent servers are
not equality fixtures.

211 Rust tests, 22 Python tests, 96 storage tests, all simple/extended/named/settings
wire and transaction suites, and unchanged ActiveRecord adapter qualification pass.
New recovery checks exercise both WAL layouts and checkpoint thresholds 1/1000,
committed and abandoned inserts, fresh post-recovery epochs and corrupt defaults.
The initial recovery harness incorrectly used a fresh psql connection per command;
it now holds a real persistent connection for session settings and transactions.

Commands and hashes are in
[milestone evidence](../evidence/milestones/011b28-current-timestamp.json).
Raw artifacts are under evidence/runs/20261212-current-timestamp.

## Discourse import audit

The retained plugin-containing capture has 401 tables. Testing each original
CREATE TABLE independently in an otherwise empty table catalog accepts 365.
All 14 CURRENT_TIMESTAMP defaults across 13 tables are accepted. The 36 failures
identify remaining decimal defaults, numeric/uuid/tsvector/int4range and extension
types, table constraints and the user_options column limit. In particular,
posts.percent_rank and topics.percent_rank use DEFAULT 1.0; topics also has
DEFAULT 0.0. These need proper decimal literal semantics, not a float substitution.

This diagnostic excludes separate defaults, sequences, indexes, constraints,
extensions, COPY and query replay. Independent tables do not test the 128-table
catalog bound. It is not a faithful import or Discourse boot. A clean core fixture
is still needed to distinguish core requirements from optional plugins.

## Limits

Precision above six explicitly returns 0A000. PostgreSQL instead warns and clamps;
that behavior is not claimed. Other clock functions, arbitrary zones, date arithmetic
and the full PostgreSQL timestamp range remain unsupported. Existing serialized
transactions and resource bounds remain. The unchanged upstream score stays 2/235;
the full schedule was not rerun for this slice.
