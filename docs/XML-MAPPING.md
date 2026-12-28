# XML mapping and the no-libxml build

The pinned PostgreSQL reference lacks libxml. Squeal supports ordinary XML
values separately, but has no libxml mapping backend. Table, schema, cursor
and query mappings resolve their argument types and apply strict NULL
semantics. Table mappings bind relation OIDs before execution. Calls that
need the missing backend and XMLFOREST return SQLSTATE 0A000. XML generation
on a libxml-enabled PostgreSQL build remains outside this coverage.

The session can create unconstrained boolean and date domains, resolve
schema-qualified regclass literals, and pass typed refcursor names.
Run python3 tests/xml_mapping.py after building squeal for differential tests
of DDL, values, relation resolution and XML function behavior.
