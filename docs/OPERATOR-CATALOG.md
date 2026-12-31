# Operators and access method catalogs

The pinned descriptors provide 799 built-in operators, 146 operator families,
177 operator classes, 945 strategy entries and 714 support procedure links.
The generator reads catalog fields from the PostgreSQL 18.7 reference build.
Squeal combines those descriptors with entries from its own DDL. B-tree
index creation still checks the implemented classes separately.

A common operator name can match thousands of operator pairs. Large joins
can now use a second non-null integer key after a name or text equality.
The optimizer stops collecting keys at expressions that may fail or have
side effects. A plain OID lookup with a single literal name filter can be
deferred if at most one row matches. A simple text filter on the left side
of an inner join can restrict the rows before the final probe. The full
predicate is checked again and the row and memory limits still apply.

## Reproduction

Run from a Nix shell with the pinned reference and core-reference builds.
To regenerate, use the following commands before verification.

```sh
python3 tests/operator_catalog.py --write
cargo build --bin squeal
python3 tests/catalog_descriptions.py --write
```

Verify all five inventories by OID, 41 unchanged SELECT and WITH queries,
and seven statements exercising skewed keys and literal filters.

```sh
cargo build --bin squeal
python3 tests/operator_catalog.py
for t in hash_opclasses base_hash_class index_opclasses catalog_descriptions comma_equijoin operator_sanity catalog_sanity binary_cast_catalog type_sanity scalar_gin_storage operator_kinds operator_links operator_ddl create_operator; do
    python3 "tests/$t.py" || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

Run the two upstream files on a fresh in-memory server.

```sh
set -eu
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
echo "$out"
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
target/debug/squeal --listen 127.0.0.1:$port --database regression --regress-module "$base/build/src/test/regress/regress.so" --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup opr_sanity >run.log 2>&1 || test $? = 1
cat run.log
```

All 53 catalog observations and the fourteen related suites passed.
Lint passed. The unit suites passed 497 Rust and 26 Python tests, with six Rust tests ignored.
Run `pair-zk2Hmq` matched test_setup. The opr_sanity diff fell from
311 to 45 added or removed lines relative to milestone 595. The file
still fails, so there is no new upstream pass.

## Limits

Procedure links are checked by numeric OID. Some routines still lack
pg_proc descriptors, which affects display by name and the documented
operator function list. Catalog entries alone confer no support for
execution, index creation or access-method validation. Other outstanding
differences include a correlated ARRAY constructor, two correlated
binary-coercion checks, regprocedure output for count and amvalidate.
