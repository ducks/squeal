# Shared implementation and operator procedure metadata

Slice 588 adds 410 pg_proc rows with comments from the pinned PostgreSQL
18.7 catalogs. They cover leakproof builtins, scalar aliases that share
implementations across types, large object functions, B-tree equal-image
support and linked planner support routines. The generated descriptors
keep regprocedure argument OIDs and regproc ambiguity in sync. Catalog
lookup does not make these functions executable or apply PostgreSQL
planner security decisions to Squeal queries.

## Reproduction

Run the following in the Nix shell with the pinned reference build.

```sh
python3 tests/type_metadata.py --write
cargo build --bin squeal
python3 tests/catalog_descriptions.py --write
cargo build --bin squeal
python3 tests/type_metadata.py
python3 tests/operator_sanity.py
python3 tests/routine_languages.py
python3 tests/catalog_descriptions.py
RUST_MIN_STACK=8388608 make test
make lint
```

All 19 differential checks matched, including 17 queries from opr_sanity
and all 345 leakproof procedure identities. The language and argument
metadata test matched 1,136 builtins and seven user routines through
restart. All 1,142 procedure and operator descriptions and eight related
catalog queries matched.

For the diagnostic run use a fresh in-memory server with test_setup.

```sh
base=$(realpath .cache/core-reference)
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
target/debug/squeal --listen 127.0.0.1:$port --database regression \
  --regress-module "$base/build/src/test/regress/regress.so" \
  --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
LC_ALL=C TZ=UTC "$base/build/src/test/regress/pg_regress" \
  --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" \
  --expecteddir="$src" --dlpath="$base/build/src/test/regress" \
  --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression \
  --encoding=UTF8 --use-existing test_setup opr_sanity
```

Run pair-7GLSU3 passed test_setup. The unchanged opr_sanity file still
failed with 327 inserted or deleted lines compared with 697 in the
milestone 586 schedule. Open gaps include correlated ARRAY projections,
binary cast rows, operator and aggregate metadata, and access method
validation. This slice adds no upstream pass.

Lint, 496 Rust tests and 26 Python unit tests passed. Six Rust tests were
ignored. The additional catalog and related scripts below passed. The
comma join script formerly expected a row-limit error for the nullable
join with a leading inequality. Both the baseline release and the debug
build returned 46 rows in the count instead. The script now compares that
count directly with PostgreSQL and keeps both remaining limit checks.

```sh
for t in aggregate_catalog bootstrap_catalog catalog_acl_arrays catalog_capacity_storage catalog_descriptions catalog_oid_indexes catalog_options catalog_sanity catalog_vectors collation_catalog column_catalogs companion_catalog constraint_catalog conversion_catalog index_catalog planner_catalog publication_catalogs toast_catalog comma_equijoin operator_sanity type_sanity type_discovery type_visibility create_cast routine_languages aggregate_registry; do
    python3 "tests/$t.py" || exit 1
done
```
