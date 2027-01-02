# Numeric range keys in GiST

Slice 808 packs exact numrange values in pages ordered by bounds. Each page
retains an envelope computed with range_merge. Overlap probes skip
disjoint envelopes, then recheck the exact bounds. The index can
reconstruct the range separately from a preceding inet_ops key.

Supported layouts are a numeric range alone and a leading inet_ops key
followed by a numeric range. Numeric range scans support overlap only.
The differential test exercises wide bounds, page boundaries, NULL,
empty ranges, non-covering projections, and restart in each WAL layout. All 18 observations per layout matched PostgreSQL.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/gist_numrange.py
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

Run pair-CO9COy ran gist directly. The wide numeric section matched, including both 200-digit bounds and
the index-only plan. The separate multi-index DROP, lateral and circle
expression changes are absent on this branch.
