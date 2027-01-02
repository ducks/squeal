# Multiple spatial GiST keys

Slice 806 maintains a packed tree for each geometric key of one
index. The optimizer can probe a key by attribute number, leaving
additional filters to the heap recheck. The catalog exposes key order
independently of included columns. This slice supports distinct point,
box, circle and polygon columns and excludes INCLUDE on composite
indexes. Tree layout is local to Squeal.

Both WAL layouts matched 19 PostgreSQL observations with catalog
metadata, EXPLAIN, first and later keys, rechecks and restart.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/gist_multi.py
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing gist >run.log 2>&1 || test $? = 1
cat run.log
EOF
bash "$focused_script" target/debug/squeal
```

Run pair-rmT73q ran gist directly. Ordinary multi-column scans matched. Expression and
mixed inet/range keys, lateral rescans and index list drops remained
outstanding on this branch.
