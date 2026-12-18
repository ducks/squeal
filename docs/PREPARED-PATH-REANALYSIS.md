# Prepared statements and empty search paths

Slice 011b51 is qualified. Prepared statements retain their original SQL
source, resolved parameter types and analysis path. Bind and tuple-producing
Describe reanalyze the source when the path changes. Describe for a command with
no result tuple does not trigger namespace reanalysis, matching the observed
PostgreSQL behavior. Result and parameter contracts remain fixed.

Replacement plans are immutable objects. Portals already bound to an older plan
retain it and their snapshot; refreshing the statement cache does not change
those targets. Source accounting counts each retained plan generation, including
plans held only by portals, conservatively charging shared source per generation.
Two resource tests verify retention, release and atomic failure at the source cap.

Empty search_path hides unqualified public names and keeps explicit public names
and implicit pg_catalog lookup. SQL SET search_path = '' reports a quoted empty
identifier (`""`), whereas set_config with an empty value reports an empty string.
Both have no visible public namespace. The settings retain normal session/local
transaction scope and reset behavior. Other user schemas remain unsupported.

The real PostgreSQL/Squeal probe in tests/search_path.py passes 96 successful
comparisons and 25 error checks, including lookup failures, inferred parameters,
sequence/default behavior, enum COPY, old read/write/type/sequence portals,
rollback, local settings, reset and session isolation. This is not whole upstream
regression credit. RowDescription source-table/attribute fields are excluded
because Squeal still reports zero. Enum OIDs are compared by declared identity;
server-local numeric allocations differ. Error checks compare SQLSTATE and primary
message, not full error-frame ordering. COPY of regclass remains explicitly
unsupported and is recorded separately.

The unchanged Discourse dump passes line 16 and now fails at line 17 with 42704
for check_function_bodies. Full dump restore and Discourse application boot are
still unqualified. Qualification passes 271 Rust tests, 22 Python tests, 103 specs, 2,074 SQL
comparisons and wire/transaction/ActiveRecord checks. See the milestone report
for exact commands, artifacts and remaining gates.
