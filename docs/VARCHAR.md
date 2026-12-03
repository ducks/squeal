# Varchar

011b4 implements `varchar`, `character varying`, and bounded declarations such
as `varchar(255)`. Values carry OID 1043 and variable width. Bounded output
metadata uses the PostgreSQL typmod convention, declared character length + 4.
The captured Discourse schema has 638 varchar columns.

Length counts Unicode characters, not bytes or grapheme clusters. Assignment
rejects excess characters with 22001, except excess ASCII spaces, which may be
removed. Explicit casts truncate any suffix at a character boundary. Multirow
assignment failures remain atomic. Lengths and values survive crash recovery;
invalid stored bounds and oversized stored values are rejected.

Parameter inference records unbounded varchar and applies the column/cast limit
separately. Text and binary parameters carry validated UTF-8. Mixed string
comparisons use text operators; common-type expressions preserve varchar/name/
text resolution and shared typmods. `NULLIF(varchar,varchar)` returns text.

The actual `varcharin(cstring, oid, int4)` input routine is registered as OID1046.
Its third argument is raw typmod and its result metadata is unbounded varchar.
`pg_input_is_valid` and `pg_input_error_info` accept bounded varchar type names.
The immutable type catalog now advertises eleven implemented types.

## Planner limits

Squeal does not implement PostgreSQL's general custom-plan constant folding.
An oversized INSERT parameter can therefore fail at Execute rather than Bind,
with the same 22001 error. A COALESCE whose selected branch becomes constant can
acquire a more specific portal typmod in PostgreSQL while Squeal retains the
statement typmod. These are explicit known gaps, not exact protocol passes.
Column-based mixed-typmod tests exercise real metadata resolution without
normalizing response frames. Schema-qualified type names, arrays, fixed-width
SQL CHAR and locale-specific collations remain separate work.

## Validation

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-wire test-extended-wire test-named-wire test-transactions test-storage'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

The independent cases cover bounded/unbounded columns, Unicode, excess spaces,
invalid declarations, cast precedence, inferred parameters, input routines,
binary metadata, transaction failures and restart recovery. The whole upstream
score remains 2/235; the Discourse import gate is still incomplete.

Passed: 868 differential SQL statements (60 new), 74 new exact protocol cases,
two new scripts, all previous differential cases, 102 Rust tests, 15 Python
tests, 24 storage tests, 14 simple-wire, 23 extended-wire, 18 named-wire and seven
transaction tests, plus lint. Actual ActiveRecord reads now also exercise smallint
and bounded varchar Unicode values with matching raw and cast Ruby values on
both servers. Two planner-gap assertions remain separate from parity credit.
