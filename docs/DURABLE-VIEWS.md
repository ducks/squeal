# Durable view integration, in progress

Slice 011b84 is unfinished. Native CREATE VIEW, CREATE OR REPLACE VIEW, DROP VIEW
RESTRICT, view comments and view-column comments store real bounded definitions.
Views share the relation OID namespace; replacement retains the identity and
requires the same existing output names/types, while allowing appended columns.
Drop removes comments and checks dependencies. Prepared utility parsing does not
allocate or mutate; execution reserves an identity, and rollback burns newly
reserved identities without retaining their definitions.

The catalog reads older records without a views field as an empty registry.
Definitions carry versioned encoded query data, validated against current source
identities and frozen descriptors. Catalog and delta round-trip tests execute
decoded queries against current base rows. This is not yet process-crash view
recovery qualification.

The focused live DDL suite passes 23 successful conversations, 13 SQLSTATE checks
and prepared utility checks against PostgreSQL 18.7. Comment probes use computed
output expressions; catalog column-origin metadata remains a separate gap.

## Unchanged restore

The captured dump SHA-256 remains
`caae1fef020e9c2f9feb31870b9e0d6e834ad9f5b1fff9a0f345d742223fe688`.
A complete diagnostic run exits with psql status 3 at line 28985:

```sql
ALTER TABLE ONLY public.access_control_lists
    ADD CONSTRAINT access_control_lists_pkey PRIMARY KEY (id);
```

Before this error, the unmodified dump creates 401 tables, 367 sequences, eight
functions and one view, and imports all 6,302 rows in 401 COPY commands. Adding
primary keys is the next measured restore gap. Full schema restore and Discourse
boot/request replay are still unqualified.

The earlier 30- and 180-second runs timed out without identifying a SQL blocker.
The successful diagnostic used a 600-second limit and retained stdout/stderr:

```sh
nix-shell --run 'python3 tests/strict_restore.py --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql --output evidence/runs/20261221-durable-views/strict-600 --timeout 600'
```

## Read execution requirements

SELECT from views still fails explicitly with 0A000. The executable observations
in `tests/view_evaluation_reference.py` establish boundaries for the next work:

- Plain views can avoid an unused nonvolatile expression that would fail.
- A view's LIMIT prevents an outer filter from being pushed below that limit.
- OFFSET consumes projected rows, including their errors; it does not merely
  skip expression evaluation.
- Volatile view outputs can execute even when not selected, and repeated output
  references must reuse one value per row. Sorting can consume more rows than
  the final page returns.

The test-only projection substitution helper preserves labels/types, CASE/IN
and scalar-array comparison scopes, rejects volatile output mappings, and bounds
expression expansion. It does not yet enable view reads. Planner integration
must preserve outer-join null extension, bounded transitive source snapshots,
cycle/depth/total-expansion limits and prepared result-shape validation. Ordered,
limited and volatile views need their evaluation boundaries preserved; eager
materialization or unconditional expression substitution is insufficient.

Validation so far: `make lint test`, `make test-view-ddl`, targeted projection
tests, the evaluation reference probe and unchanged dump diagnostic. Remaining
gates include actual view reads, crash/restart and corrupt-definition storage
tests, full SQL regressions after integration, and the rest of the application
milestone. Whole upstream coverage remains the last measured 2/235, not rerun.
