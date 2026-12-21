# Wider bounded join sources

Joined source descriptors now allow 512 columns. This is independent of the
existing 128-column limits for stored tables and SELECT output. A query may
therefore join several wide tables and project a small result without being
rejected solely because the intermediate source has more than 128 columns.

The same cap applies to explicit join trees and comma-separated sources. A
513-column source fails during binding, including when its input is empty or
LIMIT 0 would suppress row execution. SELECT * still cannot exceed the existing
output-width limit.

This changes no table/storage format, join algorithm or other resource limit.
Candidate Cartesian products remain limited to 10,000 rows, value payloads to
32 MiB, and source trees to 64 levels. Snapshot budget checks still apply. These
are logical workload limits, not a bound on total process RSS.

## Qualification

```sh
nix-shell --run 'cargo fmt && make lint test test-wide-joins test-sql'
```

Unit checks exercise 512/513-column boundaries, empty inputs, LIMIT 0, output
width, snapshot budgets, row-product limits and wide payload rejection despite
a narrow projection and LIMIT 1. Live comparisons exercise explicit/comma joins
and prepared parameters.

The test also extracts the original posts/topics/categories CREATE TABLE
declarations and the unchanged SELECT body of the captured badge_posts view.
It seeds real rows spanning public/restricted categories, disabled badges,
invisible/deleted topics, deleted posts, orphaned category references and allowed
or excluded post types. Squeal and PostgreSQL agree on 50 output columns and the
three retained posts, including after Squeal is killed and restarted.

That selected-body comparison checks names, types, modifiers, formats and row
values. Dynamic table OIDs and column-origin metadata are excluded explicitly;
rows are sorted only in the test comparison because the original query has no
ORDER BY. This is not full wire metadata parity, CREATE VIEW support, full dump
restore or actual Discourse application qualification. Durable view identity,
dependencies and read expansion remain next.
