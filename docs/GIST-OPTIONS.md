# Spatial build options

Slice 803 validates geometric GiST buffering and fillfactor options and
persists them in the definition. Fillfactor determines the branching
factor in the packed tree. Buffered builds prepare batches of sorted
entries and merge ordered runs. Auto chooses batches above the local
tree size threshold. These are Squeal construction strategies and do
not reproduce PostgreSQL physical page layouts or split history.

Both WAL layouts matched 17 observations covering valid and invalid
options, index definitions, ALTER, REINDEX, restart and KNN.
SQL rendering uses a canonical buffering then fillfactor option order.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/gist_options.py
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

Run pair-r7kAEo ran gist directly. Option diagnostics matched. Multi-index drops,
lateral rescans and multi-column indexes were still outstanding on
this branch.
