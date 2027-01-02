# PL/pgSQL scalar RETURN with a FROM clause

Slice 850 parses scalar RETURN expressions over a relation and executes
the query in the caller’s session, resolving source views anew for each
call. The scalar result comes from the first row and is NULL on an
empty result. The session keeps temporary views alive when their
catalog contains no tables.

The focused comparison matched 15 PostgreSQL observations, including
a temporary view replacement and rollback, an empty relation and an
ordered query. SQL PREPARE matched 46. Only volatile, parameterless
PL/pgSQL functions invoked in a standalone SELECT are supported here.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/return_from.py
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

Run pair-VNao1B passed test_setup. The first two simple-expression view changes matched. The third requires a temporary view with a shared aggregate subquery. Other remaining gaps include block-local DDL, schema resolution, sequence and partition support and cache modes.
