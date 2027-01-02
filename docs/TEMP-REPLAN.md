# Revalidation of temporary SELECT results

Slice 810 routes ADD COLUMN and DROP COLUMN to the session catalog.
When dropping the last temporary table removes that catalog,
SQL EXECUTE rebinds against an empty catalog and emits a missing-table
error. Cached results still validate their original tuple descriptor.
Recreation with the original schema and rollback both restore usability.

The focused test matched 22 PostgreSQL observations, including explicit
column projections, rollback, type changes in SELECT * and missing
relations. The existing SQL PREPARE comparison matched 46 observations.
Temporary type rewrites and fallback to a shadowed public table remain
outside this slice.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/temp_replan.py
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

Run pair-EiVeaJ passed test_setup. The initial DROP and recreation, result shape changes, and view section matched. PL/pgSQL functions, named search paths, temporary sequences, LIST partitions and cache mode still differ.
