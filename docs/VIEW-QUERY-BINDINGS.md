# Stored view query bindings

Slice 011b83 implements a native query representation for subsequent durable
view integration. It was initially compiled for kernel tests only. In-progress
slice 011b84 now uses it for catalog validation and definition DDL; see
[durable view integration](DURABLE-VIEWS.md). Nested views and dependency-aware
read snapshots remain unfinished.

Capture uses the ordinary parser and binder, expands wildcards once, records
native source relation OIDs, and replaces column names with qualified attribute
positions and expected types. Output names and types are frozen. ORDER BY output
aliases retain the output position selected by the initial binder. Literal
casts resolved during binding retain the creation session's timezone.

Reading resolves source identities against the current catalog and prepares the
stored query through the ordinary engine. It reads current rows, not a stored
result. Missing identities, missing or changed attributes, unresolved expression
names/parameters, unused dependencies and changed output descriptors fail.
Typed literals are checked against the native stored-value/type invariants.

The versioned JSON representation has a 256 KiB input/output limit and uses
Serde's decoding recursion bound. Capture requires a successful decode and
prepare before accepting a definition. Decode alone checks encoding and version;
prepare performs catalog-dependent semantic validation. Existing source width,
result width, row-product and payload limits still apply.

`make test-view-queries` executes the unchanged captured badge_posts SELECT and
original base-table declarations against PostgreSQL 18.7 and Squeal. It exports
the live reference rows and names, then executes the query after serialization
and decoding in the native kernel. All 50 output names and three complete rows
match. Unordered rows are sorted for comparison. The ordinary live SELECT also
compares types, excluding relation OIDs and column-origin metadata. This does
not qualify wire metadata for persisted views or view crash recovery.

Unit tests cover source/attribute identity, frozen wildcard expansion, new rows,
ORDER BY alias collisions, creation-time timezone, registered enum literals,
malformed typed literals,
invalid attributes, unresolved nodes, missing/unused dependencies, versions and
the byte bound. Rename and column-addition tests modify native catalog fixtures;
they do not claim SQL ALTER RENAME or ADD COLUMN support.

Stored sources currently require native public tables. Table functions, catalog
sources, nested views, parameterized definitions and subqueries remain outside
this kernel's supported scope. Function/operator dependency identities and
transitive expansion limits still need qualification before general durable
views are exposed. Full schema restore and actual Discourse requests remain the
application gates; the whole-file upstream result remains 2/235, not rerun here.
