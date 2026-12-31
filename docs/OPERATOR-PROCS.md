# Operator procedures and aggregate signatures

PostgreSQL 18.7 supplies fourteen additional operator functions with distinct
descriptions and two array support routines. The catalog includes their
comments, support links and variadic JSON path parameters. Both directions of
regprocedure conversion use the aggregate catalog's stored argument OIDs.

Run in nix-shell from the repository root with the pinned reference built.

```sh
python3 tests/type_metadata.py --write
cargo build --bin squeal
python3 tests/catalog_descriptions.py --write
cargo build --bin squeal
python3 tests/type_metadata.py
python3 tests/catalog_descriptions.py
python3 tests/operator_procs.py
python3 tests/operator_sanity.py
python3 tests/operator_catalog.py
python3 tests/routine_languages.py
make lint
```

Catalog visibility adds no new executable function bodies. The full
opr_sanity regression remains open.

All commands above passed, including five focused comparisons, 1,951 builtin
comments, 19 operator sanity comparisons, 53 operator catalog observations
and 1,152 builtin and seven user routines across restart.

The local paired run used `bash /tmp/sqopr.sh target/debug/squeal` to run
the pinned pg_regress with `--use-existing test_setup opr_sanity` on a fresh
Squeal server. test_setup passed. The operator description and aggregate
identity differences disappeared. Four hunks (24 added or removed lines)
remain in opr_sanity around ARRAY subqueries, operator class validation
and two correlated queries involving binary_coercible.
