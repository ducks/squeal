# Multiple array GIN columns

Slice 720 tags each additional indexed column's posting keys with the
attribute position. The first column keeps the legacy encoding. Text
elements use the existing byte-accounted string key. Per-row duplicates,
NULL array elements, NULL arrays and empty arrays stay distinct across
columns. Validation binds its cached proof to every indexed column.
pg_index, index attributes and pg_get_indexdef expose all keys in order.

Containment and overlap now bind integer and text arrays and coerce
untyped constants. NULL elements cannot match each other. Predicate
execution still uses the ordinary evaluator and does not claim a GIN scan
plan. Multi-column definitions are limited to int4[], int8[] and text[].

## Reproduction

Run in nix-shell with the PostgreSQL 18.7 pin.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gin_array_columns.py
for t in gin_tsvector scalar_gin scalar_gin_storage unique_indexes
do
    python3 tests/$t.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Evidence

Both append and preallocated WAL matched 20 PostgreSQL observations each,
including rollback, restart, metadata, containment and overlap. The four related test
commands exited successfully. The btree_gin harness reported 28/30
unchanged contrib scripts passing on Squeal. The timetz and enum
scripts still differed from PostgreSQL.
The new Rust unit verifies separate postings and detects changed column
references after validation. The suite passed 523 Rust and 26 Python
tests with six Rust tests ignored.
Lint passed.

## Bulk projection (722)

Exact int4[], int8[] and text[] targets now use the full-width series
projection path. Bounded integer formatting and dimension-prefix sizes
replace a flat per-array charge. Heap and index budgets still apply.
Literal constructors on containment and overlap predicates fold once,
allowing count scans over the full generated relation.

The commands above for build, gin_array_columns.py, lint and test apply.
Both WAL layouts matched 27 PostgreSQL observations each, including
two 20,000-row array columns, filtering and rollback. In nix-shell
the unchanged pair below passed test_setup (pair-eHV8jo). gin still
needed pending-list support, bitmap plans, the fuzzy search setting
and dynamic SQL.

```sh
focused_script=$(mktemp)
cat >"$focused_script" <<'EOF'
set -eu
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
echo "$out"
mkdir -p "$out/results"
head -17 "$src/parallel_schedule" > "$out/first-group"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
"$1" --listen 127.0.0.1:$port --database regression --regress-module "$base/build/src/test/regress/regress.so" --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup gin >run.log 2>&1 || test $? = 1
cat run.log
EOF
bash "$focused_script" target/debug/squeal
```
