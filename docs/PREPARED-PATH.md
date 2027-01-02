# SQL prepared SELECT namespace resolution

Slice 813 retains the original SELECT for SQL PREPARE. Each execution
resolves it against the current session catalog and search path, then
validates the projection against the published descriptor. An explicit
schema qualification stays fixed. A temporary table may shadow a
public one until it is dropped.

The search-path test matched 28 PostgreSQL observations, including
incompatible result types and recovery after a path change. Existing
SQL PREPARE and temporary tests matched 46 and 22 observations.
This change excludes protocol-level unnamed plans, mutations and
constant regclass target refresh.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/prepared_path.py
python3 tests/sql_prepare.py
python3 tests/temp_replan.py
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

Run pair-jAqjBI passed test_setup. The repeated prepared SELECTs after SET search_path matched. The separate scoped ADD COLUMN and DROP notice changes are in 812. PL/pgSQL, sequences, list partitions and plan modes still differ.
