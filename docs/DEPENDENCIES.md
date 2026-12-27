# Regression prerequisites

Target: PostgreSQL 18.7, `src/test/regress/parallel_schedule` from the pinned archive.

The runner records each test's schedule stage and conservative prerequisite list.
Files outside the [standalone audit](COMPATIBILITY-REPORTING.md) require every
previous stage. This preserves all upstream ordering constraints without claiming
that those are minimal dependencies. Tests within a stage may execute together.

The schedule explicitly identifies dependencies including multirangetypes on
rangetypes, geometry on geometric types, horology on date/time types, aggregates
on create_aggregate, join/select_parallel/with on create_misc, select_views on
create_view, and psql/event_trigger on create_am. Earlier-stage retention covers
these and the shared tables/indexes required by later groups. Schedule comments
also constrain concurrency for vacuum, stats resets, event triggers, collation
providers, and parallel workers. Invoke the original schedule to preserve them.

`test_setup` loads fixture data with COPY, creates a tablespace and shared tables,
and loads functions from regress.so. The full reference build includes that C
module. Squeal cannot load PostgreSQL C modules. Reports flag direct C references;
other tests may inherit them through setup, so a missing direct flag is not proof
of C independence. The complete reference schedule passed 235/235 unchanged on
2026-11-26, including setup and final tablespace cleanup.

`boolean` is an audited standalone profile. It creates and drops BOOLTBL1-4 and uses
built-in types/operators. It passed unchanged in a fresh database without
`test_setup`, imported fixtures, external provisioned tables, or C modules.

`comments` is also standalone: six literal SELECTs need no external fixtures.
Fresh reference and Squeal runs passed, with negative controls rejecting modified
expectations. See [the audit](COMMENTS-AUDIT.md) for the client/server scope.

The [current results](STATUS.md) distinguish exact output matches from
qualified passes. For example, `int2` and `int4` read tables created by
`test_setup`. A matching transcript alone cannot qualify them while the
four C function declarations still fail. The runner records the specific
reason for each independent file in `dependency_audit`.

Direct C-module, collation, XML and logical-replication requirements receive additional labels.
These labels document known blockers, not an exhaustive feature taxonomy. No test
is removed from the 235-test denominator. Engine support and minimal prerequisites
must be revised as later slices implement real semantics.
