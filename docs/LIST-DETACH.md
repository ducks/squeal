# NULL-only list partitions and leaf detach

Slice 811 allows a NULL-only LIST bound on an integer partition key and
routes NULLs separately from numeric intervals. DETACH PARTITION
validates a staged catalog after removing the child link and keeps the
detached relation and its existing rows. Prepared inserts recheck the
current sibling bounds, including after rollback.

The focused test matched 24 PostgreSQL observations and the existing
SQL PREPARE comparison matched 46. Mixed numeric and NULL bounds in a
single list remain unsupported. DETACH excludes indexed, nested and
foreign-key dependent trees.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/list_detach.py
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

Run pair-EQ3cp9 passed test_setup. The default partition section matched. Other differences include temporary DDL, PL/pgSQL functions, named search paths, sequences and cache modes.
