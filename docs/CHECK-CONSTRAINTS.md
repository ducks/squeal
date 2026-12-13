# Named table CHECK constraints

CREATE TABLE accepts named table CHECK constraints and enforces them on INSERT
and text COPY. A false result rejects the row with SQLSTATE 23514 and the failing
constraint name. True and NULL results pass. NOT NULL is checked first, then
CHECKs in alphabetical name order. A failed multi-row INSERT or COPY publishes no
rows; sequence values already consumed remain consumed.

The supported expression subset includes column references, scalar literals,
comparisons, AND/OR/NOT, IS tests, unary signs and bounded immutable casts. Boolean,
integer, numeric, float8, text/varchar/name, internal char and oid values may be
referenced. Session-sensitive casts, such as float8 to text, reject explicitly.
Checks may reference columns declared later in the same CREATE statement.

Definitions retain their expression text and are parsed and bound against actual
columns. Recovery and prepared execution do not trust a serialized executable
plan. The same expression restrictions apply to stored definitions, preventing
functions, parameters or extra SQL statements from entering through storage.
Rows are validated against restored checks before the server begins serving.

Prepared INSERT/COPY plans include the check definitions in their schema identity.
The immutable-row validation cache includes check definitions, column names and
qualifiers as well as types and NOT NULL rules. Changing the meaning of a name
cannot reuse a previous row proof. Appends and deserialization retain their normal
proof invalidation behavior. Constraint metadata and compiled plans are included
in memory accounting.

Explicit CHECK names reserve the namespace before NOT NULL name generation.
Duplicate CHECK names fail; names can be reused on different tables. An explicit
CHECK/NOT NULL name collision fails with the catalog uniqueness diagnostic.

## Import progress

The original topics declaration now succeeds with has_category_id and
pm_has_no_category enforced. Independent original CREATE probes rise from 373 to
378 of 401: topics, javascript_caches, live_co_presences, post_revisions and
post_voting_comments are newly accepted. No checks were removed from the capture.

These remain independent declaration probes, not a full schema import. The
retained fixture includes optional plugins; separate DDL, indexes, subsequent
constraints, COPY data and application replay are not covered by that number.
Remaining declaration blockers include numeric modifiers, uuid, tsvector,
int4range, extension types and the user_options column limit. A full import must
also address the catalog's table limit. Discourse boot remains unqualified.

The retained snapshot's blocked tables with rows are post_search_data (16),
topic_search_data (12), user_search_data (3) and user_options (3). user_options has
85 columns against the current 64-column bound. The other blocked declarations
being empty does not justify omitting them from a faithful import.

## Limits and validation

Each table supports up to 32 named checks, each expression up to 8,192 bytes,
and compiled checks up to 1 MiB per table. Existing expression depth and SQL token
bounds still apply. Names are limited to 63 bytes. The initial scope excludes
unnamed/inline checks, ALTER constraint operations, functions, subqueries, IN,
CASE, arrays, context-sensitive types and CHECK options such as NOT VALID,
NO INHERIT and NOT ENFORCED. Unsupported definitions fail rather than being ignored.

Old stored tables without a checks field load with no checks. This is development
format compatibility, not a claim to detect malicious removal of metadata or to
authenticate storage. Changed SQL semantics in a future release require a storage
migration review, since expressions are rebound during recovery.

Differential tests cover accepted rows, NULL results, error ordering, failed
transactions, prepared reuse, COPY atomicity, duplicate names and sequence effects.
Failure comparisons check SQLSTATE and primary messages separately; PostgreSQL's
additional schema/table/constraint fields and failing-row DETAIL are not claimed.
Protocol comparisons use expression projections because direct-column origin
metadata remains unsupported. Storage tests exercise both WAL layouts and
checkpoint paths, uncommitted rows, corrupt expressions and violating stored rows.

See [milestone evidence](../evidence/milestones/011b30-named-checks.json) for exact
commands and results: 218 Rust/22 Python tests, 1,810 SQL statements, 45 exact CHECK
protocol conversations, 12 error SQLSTATE checks, 100 storage tests and all wire,
transaction and unchanged ActiveRecord suites pass. Whole upstream coverage
remains 2/235; this slice does not
claim another unchanged upstream regression file.
