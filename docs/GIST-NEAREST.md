# GiST point and box nearest neighbors

Slice 802 retains the exact rectangular keys in the packed tree,
including point coordinates. Projections using only those keys can be
reconstructed without a heap read. A priority queue orders subtrees
by distance lower bound and returns leaf entries by distance to the
search point. Rechecks evaluate the complete predicate on each
candidate. The path supports commuted constant searches, count(*) and
geometric subscripting. Tie order and non-finite coordinates may differ.

Both WAL layouts matched 43 PostgreSQL observations including EXPLAIN,
filtered and unfiltered KNN scans and ordinary heap projections.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/gist_nearest.py
python3 tests/gist_include.py
python3 tests/point_spgist.py
python3 tests/gist_ranges.py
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

Run pair-xlaHaK ran gist directly. The single-key point and box checks matched.
Options, multi-column and lateral plans remained pending.
