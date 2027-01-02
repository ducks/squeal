# Scoped ALTER TABLE and schema cascade notices

Slice 812 resolves ADD COLUMN against a named schema before running
the column rewrite, including float8 columns. A legacy scoped table
continues to block modifications to a shadowed public table.
The cascade formatter checks search visibility before qualifying
the name of a relation in a schema being dropped.

The focused comparison matched 15 PostgreSQL observations including
both visibility cases, and SQL PREPARE matched 46 observations. The
local shadowing checks now also verify a successful column addition,
unchanged public rows and rollback. Scoped RENAME remains unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/scoped_columns.py
python3 tests/sql_prepare.py
python3 tests/scoped_alter_target.py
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

Run pair-F5BCIa passed test_setup. The qualified ADD COLUMN and schema drop notices matched. Prepared SELECT lookup in custom schemas is covered separately in slice 813. Temporary DDL, PL/pgSQL, partitioning, sequences and plan modes still differ.
