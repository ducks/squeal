# Relational type catalogs

Slice 007i2i exposes pg_type and pg_range as immutable relations. The normal
parser, binder, filters, IN expressions, joins, ordering and prepared execution
operate on their rows. No query strings or adapter-specific OID lists select
special responses.

Pg_type is generated from the executable input-function inventory. Its 32 built-in rows
cover the supported scalar types (including tsvector and uuid), five arrays,
int4range, and the cstring/anyarray/anyrange/anyenum pseudo types. Array entries share
array_in and carry actual element OIDs. int4range uses range_in and has a pg_range
row mapping OID 3904 to int4 OID 23. Other arrays, ranges, domains and composite row types are not advertised.
[User-defined enums](ENUMS.md) add transaction-visible pg_type rows with their
durable type OIDs, enum_in and typtype `e`.
The native [public halfvec type](HALFVEC.md) adds a base-type row with local OID
8000 and executable input function 8001. Those identities are Squeal-specific;
extension comparisons resolve each server's catalog IDs separately. The shared
PostgreSQL built-in inventory excludes this native row.

| Relation | Available columns and types |
| --- | --- |
| pg_type | oid: oid, typname: name, typelem: oid, typdelim: internal char, typinput: regproc, typtype: internal char, typbasetype: oid |
| pg_range | rngtypid: oid, rngsubtype: oid |

Typinput identifies a real implemented input routine. Cstring is marked as a
pseudo type, as are anyarray, anyrange and anyenum. There are 27 base types and one range
type. PostgreSQL's
name.typelem = 18 is preserved because name contains char bytes. The supported
array entries do not imply subscripting support.

## Names, immutability and snapshots

Both unqualified and `pg_catalog`-qualified catalog names are supported through
[relation namespace resolution](RELATION-NAMESPACES.md). Custom schema resolution
and catalog shadowing remain unsupported.
Creating, inserting into or dropping these reserved names fails with 0A000,
including prepared operations and write revalidation. Quoted uppercase names
remain distinct ordinary table names.

Built-in rows are process-wide immutable values. Enum definitions add a bounded,
transaction-visible pg_type view cached per catalog. Enum snapshots retain and
charge registry metadata; built-in rows remain shared. Ordinary user tables retain
their per-portal snapshot charges, deduplication, leases and isolation.

Catalog tables are never serialized to WAL or checkpoints. Stored state containing
a user table named pg_type or pg_range is rejected rather than silently hidden
by builtin lookup. Older development data using those reserved names therefore
requires an explicit rename before upgrading.

## Compatibility boundary

Only the listed columns and supported type inventory are implemented. Other
catalog fields and relations still fail. Direct result-column origin metadata
retains Squeal's existing zero table/attribute IDs; PostgreSQL origin identities
are not implemented. Differential protocol tests use genuine expression
projections on both engines so complete frames can be compared without stripping
fields.

Reference comparisons filter PostgreSQL to the shared supported type inventory.
Separate Squeal-only assertions check that the complete local inventory contains
exactly 32 built-in types and one range, separately from dynamic enum rows. Those assertions do not claim PostgreSQL's
larger catalog inventory is reproduced.

## Actual ActiveRecord result

The unchanged initialization probe now passes on both engines. ActiveRecord
8.1.4.1, Ruby 4.0.9, pg 1.7.0 and libpq 18.6 discover the available types, execute
SELECT 1 and reuse a prepared statement with values 7 and 9, returning the same
results. The full observed queries and binary hash are retained in
`evidence/milestones/007i2i-activerecord.json`.

At the original catalog milestone, the query sequence legitimately differed:
Squeal advertised no timestamp types,
so the adapter does not issue its timestamp-decoder timezone SET. Discovery
results drive that behavior; no adapter query is intercepted or replaced.
The 007i2 catalog gate is complete. Follow-up 007i3 also qualifies actual
[adapter transactions and typed table reads](ADAPTER-OPERATIONS.md), completing
the bounded 007i gate. Model introspection, logical import and Discourse boot
remain separate milestones.

## Validation

```sh
nix-shell --run 'make test lint test-sql test-named-wire test-extended-wire test-wire test-transactions test-storage test-upstream'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/activerecord_probe.py'
```

98 Rust tests and six specification tests pass. The differential suite matches
732 SQL statements exactly (21 new), 12 new catalog protocol conversations and
two new persistent scripts, plus all prior checks. Named-wire (18), extended-wire
(23), simple wire (14), transactions (7) and storage (22) pass.
The unchanged Ruby pg client qualifies; see
`evidence/milestones/007i2i-ruby-client.json`. The unchanged upstream boolean test
passes in `evidence/runs/1796233365212457924-1293578-squeal/report.json`.
No full upstream schedule was rerun; the verified whole-file score remains 2/235.

Sources: pinned PostgreSQL 18.7 pg_type.dat, pg_type.h and pg_range.h. Actual
type identities, wire widths and executable input routines remain defined in
Squeal's type and function modules rather than duplicated adapter fixtures.
