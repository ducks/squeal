# Correlated operator family coverage

Squeal normally collects matching inner equality keys once for EXISTS.
If the remaining filter also refers to the outer row, its answer can vary
between probes with the same key. In that case the planner returns the
equalities to the filter and binds outer columns as parameters. A single
inner row must satisfy all the predicates. A local column still hides an
outer column of the same name.

## Verification

From the Nix shell with the PostgreSQL 18.7 core reference built, run

```sh
cargo build --bin squeal
python3 tests/operator_exists.py
python3 tests/correlated_exists.py
python3 tests/correlated_where.py
python3 tests/binary_cast_catalog.py
make lint
```

The operator test compares the two unchanged queries beginning at lines
1280 and 1293 of opr_sanity.sql with PostgreSQL. Its user tables exercise
duplicate keys, multiple equality predicates, NULLs, scope and both EXISTS
and NOT EXISTS.

The existing parameterized scan limits still apply. This change does not
extend polymorphic coercion support or establish a full opr_sanity pass.

All 13 statements matched PostgreSQL. The existing suites also matched
on 42 EXISTS and membership checks, 16 correlated filter checks and 11
binary cast statements covering 64 binary casts.

The paired upstream run used `bash /tmp/sqopr.sh target/debug/squeal`
with test_setup followed by opr_sanity in a fresh regression database.
Both coverage checks returned the expected zero rows. On this branch
four other differences remained, including ARRAY correlation and operator
class validation.
