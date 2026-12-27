# Anonymous tag visibility and the latest topic list

A development Rack request for `GET /latest.json` returned HTTP 200 on the
restored forum. The JSON contained topic IDs 5, 10 and 8 in that order.
The [smoke test](../tests/discourse_latest.rb) repeated this on a fresh
store copy without any preliminary tag queries. It checks the raw connection
host and port, response status and ordered IDs.

The dump has no tags. [The populated test](../tests/tag_visibility.py)
runs the full anonymous tag query with direct and group assignments,
public and restricted groups, and tags belonging to multiple groups.
It combines [nested membership predicates](IN-SUBQUERIES.md),
[a derived table](DERIVED-TABLES.md), UNION, GROUP BY and SUM.
The test reuses a prepared statement after a transaction changes category
visibility, rolls it back, grants a group permission and checks the result
again after restart. All 41 observations matched PostgreSQL 18.7 on each
of the append and preallocated WAL layouts.

## Reproduction

Run in the project Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
make lint test
make test-tag-visibility test-tag-counts
make test-sql test-storage
make test-wire test-extended-wire test-named-wire
make test-view-queries test-view-reads test-grouped-joins test-wide-joins
```

Lint passed along with 423 Rust tests (six ignored), 24 Python unit tests,
2,074 SQL comparisons, 203 storage tests and 55 wire tests. The focused
probes matched 32 membership and 42 derived table observations.

For the separate Rack smoke test use the [development setup](INDEX-CATALOG.md#development-request)
with a disposable copy of the restored fixture, the release binary and an
isolated Redis. From the Discourse checkout with its development environment
configured, set PGHOST to 127.0.0.1 and PGPORT to the listener used by Rails.

```sh
bundle exec ruby ~/dev/squeal/tests/discourse_latest.rb
```

This used Discourse 4b36feff16f with newer dependencies and plugins disabled.
The original dependency locks, plugins and browser rendering remain unverified.

## Next application failure

A follow-up GET of `/t/5.json` returned HTTP 500 in TopicsController while
counting posts. The failure reproduces with `SELECT COUNT(*) FROM posts`.
The parser reports an unsupported expression at the star.
