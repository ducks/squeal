# Ordinary schema elements

An ordinary CREATE SCHEMA accepts up to 32 embedded CREATE TABLE,
CREATE VIEW and CREATE INDEX elements. Execution creates tables before views
and indexes on a single candidate catalog. Explicit target schemas must agree.
The new schema precedes the current search path during resolution, including
view sources. Session settings remain unchanged. Whitespace-only paths retain
their spelling while resolving as empty.

ALTER SCHEMA RENAME retains the namespace OID and stored relation keys. This
path excludes schemas with legacy AUTHORIZATION tables and stored routines.
IF NOT EXISTS applies to schemas without elements. Explicit authorization
retains its existing narrower grammar.

Run python3 tests/schemas.py and python3 tests/schema_elements.py after
building squeal. These exercise ordinary and authorized schema operations.
Maintenance-time routine execution is separate.
