# Bounded PL/pgSQL local table SQL

Slice 852 executes local DDL and INSERT statements in the caller’s transaction.
The parser validates each target against the temporary table created by
the function. The normal function binder resolves overloads and coerces
positional arguments. Each statement resolves its local table afresh.
The SELECT INTO result is assigned to the declared local before DROP
and RETURN.

The supported straight-line block has one scalar result variable,
one CREATE TEMP TABLE, literal or positional VALUES rows, one SELECT
INTO, a matching DROP TABLE and RETURN. The focused test matched 13
observations including repeated calls, rollback, NULL and an existing
same-named shared table. SQL PREPARE matched 46 observations.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/local_sql.py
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

Run pair-F42rYL passed test_setup. The three cache_test calls matched. Dynamic DDL loops and the aggregate temporary view need separate changes, as do cache mode and other session behaviors.
