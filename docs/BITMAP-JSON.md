# GIN bitmap execution metrics

Slice 748 supports EXPLAIN (ANALYZE, FORMAT JSON) on simple array
GIN bitmap queries. It executes the index search, evaluates each recheck
and residual predicate and reports actual tuple counts. Per-loop numbers
keep two decimal places when extracted through JSON operators.
Output covers plan topology, names, loop counts and row metrics. Cost,
timing, buffer statistics and other plan types remain outside this slice.

Five plan comparisons matched PostgreSQL for index and heap rows, loops,
node metadata, filter and recheck counts, including empty result sets.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/bitmap_json.py
make lint
RUST_MIN_STACK=8388608 make test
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

Run pair-dYDQwV passed test_setup. Unchanged gin still required dynamic
PL/pgSQL query integration.
