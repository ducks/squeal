# GiST circle expression keys

Slice 807 supports GiST on circle(point_column, constant_radius) paired with
the same point column. The index persists the radius and packs exact
centers in its tree. A circle containment search expands the search
rectangle by the indexed radius and rechecks from the exact centers.
The count path includes null keys. Ordered index-only scans report
PostgreSQL's unsupported lossy-distance error during execution.

This support excludes arbitrary expressions, variable radii and other
key pairings. The differential test covers restart, NULL and a second
radius in both append and preallocated WAL layouts. All 27 observations per layout matched PostgreSQL.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/gist_circle.py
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

Run pair-zcHIzJ ran gist directly. The expression section matched, including verbose plans, counts, rechecks,
and the lossy-distance error. This branch still differs on multi-index
DROP, lateral searches and mixed inet/numrange indexes.
