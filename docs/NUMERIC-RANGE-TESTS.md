# Numeric and range comparisons

Run the focused suite from the repository root with the pinned PostgreSQL
18.7 reference available under `.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'make test-numeric-ranges'
TMPDIR=/tmp nix-shell --run 'make -n test-upstream-sql'
```

The first command builds Squeal and runs 18 scripts covering bucket
selection, input syntax, special values, formatting, arithmetic, logarithms, exponentials,
powers, series, range operators, multiranges, aggregates, indexes and
exclusion constraints. Each script starts its own servers. A failed check
stops the target. Individual scripts remain runnable after the build.

The second command prints the larger suite's execution plan. The focused
target is a prerequisite so the broader suite runs each comparison once.
These checks do not assign a pass to either upstream regression file.

## Evidence

All 3,305 observations matched PostgreSQL 18.7. Squeal also rejected
conflicting checkpoint and WAL rows. The dry run listed each of the 18
scripts exactly once.
