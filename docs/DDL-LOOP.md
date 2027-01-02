# Temporary DDL in PL/pgSQL loops

Slice 854 validates a volatile void PL/pgSQL block with an integer local, conditional cascade, temporary table created from an integer series, temporary view and FOR SELECT RAISE NOTICE loop. The loop consumes actual view rows, respects client_min_messages and refreshes the source on each call. All 12 observations including notices, repeated calls and rollback, plus 46 SQL PREPARE observations matched PostgreSQL. This excludes persistent table conflicts, multiple loop columns, arbitrary control flow and complex format strings.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/ddl_loop.py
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

Run pair-sx9TWK passed test_setup. The PL/pgSQL DDL loop now matches. plancache still differs on prepared sequence rebinding, temporary view inputs and plan selection in this isolated branch.
