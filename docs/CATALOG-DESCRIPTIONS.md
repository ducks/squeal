# Builtin catalog descriptions

pg_description now exposes comments from the pinned PostgreSQL 18.7
catalogs for registered builtin procedures and operators. The generator
reads a clean Squeal inventory, looks up each class and object OID in
the reference cluster and records the original text. No reference
connection is needed at runtime. Existing extension and relation comments
remain keyed to their own object classes.

pg_proc.tableoid identifies pg_proc (1255). Wildcard expansion and column
privileges exclude this system column. The join executor can use a pair
of equality keys followed by an integer constant comparison, rechecking
the full condition before emitting a match or null-extending a left row.

When adding builtin procedures or operators, regenerate the inventory in
the Nix shell after preparing the pinned reference and building Squeal.

```sh
cargo build --bin squeal
python3 tests/catalog_descriptions.py --write
cargo build --bin squeal
python3 tests/catalog_descriptions.py
python3 tests/init_privs.py && python3 tests/extension_comments.py
python3 tests/relation_comments.py && python3 tests/routine_languages.py
python3 tests/vector_storage.py && python3 tests/pg_trgm_storage.py && python3 tests/unaccent_storage.py
python3 tests/comma_joins.py && python3 tests/cross_join.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The inventory is limited to registered builtins. User function and
operator comments, missing signatures and complete opr_sanity output
remain outside this slice.

The isolated branch matched 692 descriptions, including 686 procedures
and six operators. The comparison includes three unchanged opr_sanity
queries, a left join with a nonmatching sub-object, two positive joins,
a wildcard check and a pg_attribute visibility check. Grant, extension
and relation comment comparisons, six extension storage tests and 45
comma and cross join observations passed. Strict lint passed.

The first unit run exposed three memory budget failures for generated
comment tables. The engine now reserves the builtin description table
once whenever a relation comment or extension requires a local copy.
The Rust rerun passed 480 tests with six ignored.
