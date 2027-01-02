# Dynamic text queries in FROM

Slice 747 adds a named text parameter for PL/pgSQL functions returning
SETOF text via RETURN QUERY EXECUTE. The expression can prepend a constant
string. SET enable_seqscan and SET enable_bitmapscan affect dynamic
queries in invocation order and persist through normal session settings on
success. Dynamic plans use the local table catalog when appropriate.
Only standalone simple-protocol SELECTs with zero or one ordinary table
are supported. Nested dynamic sources, writes, multi-command strings,
switched roles and isolated read-lock tracking are outside this slice.

Both WAL layouts matched 27 PostgreSQL observations including restart,
rollback, lateral references, temporary tables, output validation and
record aggregation. Separate Squeal checks rejected DELETE, stacked
commands and nested table function calls and preserved the table.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/dynamic_return.py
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

Run pair-C5xRda passed test_setup. Unchanged gin still required the fuzzy setting
and dynamic JSON plan execution on this branch.
