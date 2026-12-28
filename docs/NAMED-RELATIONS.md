# Named relations

SQL statements resolve qualified tables and views into keys scoped by the
namespace OID. Public relations retain their storage keys. The reserved
identifier prefix keeps generated names distinct. Query aliases preserve
the original relation name and pg_class reports the unqualified name with
the namespace OID.

Simple search paths support up to two unquoted lowercase names, plus the
existing empty, public and default forms. The first existing schema receives
new tables and views. Earlier schemas shadow later ones on lookup. DROP
SCHEMA CASCADE stages view and table deletion before removing the namespace.

The current scope covers simple relational statements through the session
parser. General function and type search paths, all utility commands,
schema elements and full per-schema privilege enforcement are separate
work. Internal keys must fit the existing 63-byte identifier budget.

Run python3 tests/named_relations.py to compare nested transactions, duplicate
names, views and drops against PostgreSQL and verify recovery in Squeal.
