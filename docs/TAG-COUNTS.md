# Tag totals and assignments

Slices 011b128 through 011b132 cover the set operations and aggregation
in Discourse's tag-count query. See [UNION](UNION.md), [GROUP BY](GROUP-BY.md),
[integer SUM](SUM.md) and [mixed-width joins](JOINS.md).

Each SELECT in a compound query applies its filter and computes its own
groups. Each group has one accumulator per distinct nonvolatile SUM
argument. The executor charges accumulator storage against the grouping
budget together with keys and representative rows. An empty grouped
query emits no rows. An ungrouped SUM still emits one NULL. An ordinary
view can supply input rows, including to a grouped arm of a UNION.
Stored aggregate, grouped and compound view definitions remain unsupported.

## Application check

The pinned dump has no rows in the five tag tables used by these probes.
[The differential test](../tests/tag_counts.py) populates them separately.
The totals query joins bigint tag references to integer keys, filters
categories, groups by the primary key, selects the tag name and slug,
then orders by the SUM alias and tag name. The assignment query removes
duplicates across direct and group-based assignments. A third query
combines per-category totals using both UNION and UNION ALL. The probes
include a join above the nested-loop budget, equal totals, repeated
memberships, NULL counts, empty inputs, invalid grouped references,
prepared execution and restart.

The [development setup](INDEX-CATALOG.md) with newer dependencies and
plugins disabled initialized against the restored database. ActiveRecord
executed the three fragments individually, each returning zero rows as
expected. The full GET /latest.json still returned HTTP 500. Its tag
visibility predicate contains nested IN and NOT IN subqueries and a
derived table. The first IN subquery raised SQLSTATE 0A000 at this stage.
The later [tag visibility tests](TAG-VISIBILITY.md) cover the complete
query and a successful request.

## Verification

Run with Rust 1.86 and PostgreSQL 18.7 in the project Nix shell.

```sh
make lint test test-tag-counts
make test-sql test-storage
make test-wire test-extended-wire test-named-wire
make test-view-queries test-view-reads test-grouped-joins test-wide-joins
```

The focused PostgreSQL checks passed 68 UNION, 49 grouping and 29 SUM
observations. The integration probe passed 80 observations per WAL layout.
Lint, 420 Rust tests (six ignored), 24 Python unit tests, 55 wire tests
and 203 storage tests passed.

The first SQL run matched 2,074 statements but timed out on Sync after
a 128-column insert. Running `make test-sql` alone with unchanged timeouts
passed the entire suite, including all 22 wide-schema protocol checks.
