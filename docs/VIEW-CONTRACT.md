# Native view implementation contract

The unchanged Discourse dump contains one view, `public.badge_posts`, beginning
at line 2077 and ending at 2131. In-progress slice 011b84 now accepts that
definition; unchanged restore next stops at PRIMARY KEY, line 28985. This document
records PostgreSQL 18.7 reference behavior and the implementation work it requires;
it does not qualify native view reads. See [current integration status](DURABLE-VIEWS.md).

## Executable observations

`make test-view-reference` records 67 SQL observations and a prepared-result
change check against pinned PostgreSQL. Source archive, selected source files,
reference manifest and binaries are verified before running. The three original
base table declarations and original view definition are extracted unchanged
from the captured dump. Explicit synthetic rows exercise allowed/excluded post
types and a category visibility change through that view.

- A view has a relation identity and `relkind = 'v'`, with real output names,
  type OIDs and type modifiers. Unknown NULL/string outputs become text.
- Reads evaluate current base rows. Views cannot be implemented as a saved
  result table or an empty table with the correct columns.
- Source relations bind when the view is created. Renaming the source and
  creating a different table under its old name does not redirect the view.
  Changing the reader's search_path does not change the view's dependencies.
- Star expansion is fixed at creation. A nested view created with SELECT *
  retains its old columns when its source view later gains a trailing column.
- OR REPLACE preserves identity and comments. Existing output columns must
  retain order, names, types and type modifiers; appending columns is permitted.
  Shortening, renaming or changing the type/modifier fails with 42P16.
- Duplicate columns fail with 42701; too many explicit aliases fail with
  42601. Missing source tables/columns fail at creation.
- Dependent views block DROP with 2BP01. DROP TABLE on a view and DROP VIEW on
  a table fail with 42809. Replacement and drop roll back transactionally.
  Drop/recreate gets a new identity and does not inherit comments.
- A prepared SELECT * whose view gains a column fails at Bind with 0A000
  because its result type changed.
- ANY must preserve SQL NULL and empty-array semantics: a matching element
  wins over NULL, a nonmatch with NULL is NULL, an empty array is false even
  for a NULL left operand, and a NULL array produces NULL.

The source audit covers `commands/view.c` creation-time analysis and
checkViewColumns, `rewrite/rewriteDefine.c` dependency registration, and the
rewrite/dependency implementation. These are guidance for independent native
behavior, not PostgreSQL code executed inside Squeal.

## Implementation sequence

1. Slice 011b79 adds bounded parenthesized join sources and implicit table aliases. The
   unchanged view uses both. Preserve join structure, qualification, errors and
   depth limits; do not strip parentheses or replace its text in the harness.
2. Slices 011b80 and 011b81 add scalar ANY/SOME/ALL comparisons and typed ARRAY constructors through the
   ordinary expression binder/evaluator, including parameters, NULLs, empty
   arrays and resource bounds. The existing array codec is not this expression
   feature. Native trigger WHEN expressions also need this capability.
3. The 011b81 SELECT-body probe reached the 128-column joined-source limit.
   Slice 011b82 qualifies 512-column sources with retained row-product/payload
   limits and matches the captured SELECT body through a native restart.
   Slice 011b83 qualifies the [stored query binding kernel](VIEW-QUERY-BINDINGS.md),
   including the captured SELECT after serialization. It does not expose DDL.
   Add durable view definitions with allocated relation identities, frozen output
   descriptors and creation-time resolved dependency identities. Expand view
   queries through the normal read planner. Snapshot acquisition must include
   transitive dependencies with bounded depth, cycle detection and memory
   accounting. Avoid eagerly evaluating unused rows or changing limit/error
   behavior through an implicit materialization step.
4. Integrate CREATE/OR REPLACE/DROP, comments, dependency rejection, prepared
   revalidation and recovery validation. Unsupported view writes/options must
   fail explicitly. Read-only demo scope does not authorize ignoring internal
   application writes or accepting unsupported view DDL as no-ops.
5. Compare native behavior with the reference cases, test WAL/checkpoint recovery
   and corrupt definitions, then replay the unchanged dump. Continue to remaining
   schema/data and trigger blockers before actual Discourse boot/request tests.

General writable views, rules, materialized/recursive/temporary views, privilege
and security-barrier behavior, CHECK OPTION and arbitrary CASCADE behavior are
additional contracts. None is implied by this initial read-only view work.

Whole upstream coverage remains 2/235 from the last measured native run. The
reference observations add no Squeal or upstream pass credit.
