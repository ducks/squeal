# Session-local sequences

Slice 814 resolves temporary sequence DDL and direct sequence calls in
the session catalog. The session uses distinct identities for private
sequences and propagates value advances through rollback and savepoint
state. Dropping the last local relation releases its catalog. Recreating
a sequence with the same name starts with a fresh currval state.

The direct-call test matched 26 PostgreSQL observations including
shadowing, rollback and recreation. SQL PREPARE and sequence publication
matched 46 and 15 observations. Only direct calls with literal arguments
are covered here.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/temp_sequence.py
python3 tests/sql_prepare.py
python3 tests/sequence_publication.py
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

Run pair-rhNmhq passed test_setup. CREATE TEMP SEQUENCE and DROP SEQUENCE matched. The SQL prepared sequence binding path is still absent, along with separate temporary table, function, partition, schema and cache mode work.
