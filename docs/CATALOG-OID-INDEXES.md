# System catalog OID indexes

Thirteen read-only system catalogs expose an OID column. Squeal builds
their primary keys on the generated projection using the same uniqueness
checks as public tables. Invalid, null or duplicate OIDs prevent the
projection from being used. The keys have PostgreSQL 18.7 names and
identities. pg_class, pg_attribute, pg_index, regclass and pg_get_indexdef
describe those keys. The catalog projections are in memory. They do not
have PostgreSQL B-tree files or persistent lookup structures.

Column defaults have their own OID space. New defaults take a free
identity starting at 16384. Replacing a default changes its identity
and leaves other defaults unchanged. Dropped identities may be reused.
Older databases acquire missing identities on open. Recovery rejects
collisions. Explicit NULL constants produce no pg_attrdef entry.

pg_class.relfilenode is zero for views and the mapped bootstrap objects.
Stored relations without a PostgreSQL file mapping expose NULL. Squeal
uses a shared store and cannot report a PostgreSQL heap file number.

## Verification

Run the commands in spec 083. The PostgreSQL comparison checks 15
observations, including all 13 OID columns and their indexes, the
storage-free relation check, and default identity changes across rollback
and restart. Rust tests check coverage against actual generated schemas,
duplicate rejection and migration from older default records. The complete
upstream sanity_check query additionally needs correlated NOT EXISTS and
zero-based vector subscripting.
