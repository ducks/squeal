# Regclass resolution context

The engine now carries an explicit Public or Empty lookup context through its
binding and evaluation contexts. This slice implements that boundary for regclass;
it does not enable empty search_path through SQL. Both currently accepted session
paths resolve through public, so session behavior remains unchanged.

Early-bound regclass literals in SELECT and INSERT receive the binding context.
Runtime casts, text parameter decoding, conversion to text and wire output receive
the evaluation context. Context conversions preserve the path when attaching or
removing enum/catalog references. The catalog itself holds no session path state.

With an explicitly supplied Empty context, unqualified public names fail with
42P01. Explicit public qualification works, and output includes the public schema
when needed. pg_catalog names remain implicitly visible. Numeric OIDs retain their
identity, including binary parameters. Identifier quoting remains independent of
schema qualification, including names that contain dots or require quotes.

Engine tests use real catalogs and plans to exercise early literal binding,
runtime parameter casts, output, context conversions and unchanged catalog state.
Wire codec tests exercise text and binary regclass parameters. These internal
context tests are separate from SQL-level empty-path support and from the earlier
PostgreSQL-only [namespace contract](EMPTY-SEARCH-PATH.md).

Remaining gates are ordinary relation targets and creation namespaces, enum type
parsing, sequence resolution, and prepared source retention/reanalysis while
preserving older portals. Empty search_path must remain rejected until those
boundaries are implemented and qualified together. The unchanged dump remains
blocked at line 16; this slice makes no restore-progress claim.
