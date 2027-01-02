# SQL prepared plan selection

Slice 856 records independent generic and custom counts. SET, SET LOCAL, SHOW and RESET control plan_cache_mode. For parameterized SELECTs in auto mode, the first five custom executions accumulate estimated costs including an optimizer allowance. Later executions compare their average with the current generic plan estimate. The estimates use sequential row counts or B-tree equality cardinality and a fixed planning allowance equivalent to 300 sequential tuple visits. EXPLAIN (COSTS OFF) EXECUTE renders the chosen table plan using bound parameter types. A generic plan retains placeholders and uses the actual supplied values at execution.

All 41 observations matched PostgreSQL, including forced plans, transactional settings, an invalid mode, skewed values, consistently selective parameters and counters. The 46 SQL PREPARE observations also matched. This model rebinds on execution. Generic physical plan storage, comprehensive costing and specialization beyond direct integer equalities remain open. Statement kinds without comparable scan estimates use an equal-cost fallback plus custom planning overhead.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/plan_mode.py
python3 tests/sql_prepare.py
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup plancache >run.log 2>&1 || test $? = 1
cat run.log
EOF
bash "$focused_script" target/debug/squeal
```

Run pair-HB32ed passed test_setup. The plan selection section now matches. Earlier PL/pgSQL sections still differ in this isolated branch.
