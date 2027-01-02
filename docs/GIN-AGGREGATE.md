# GIN scans for aggregate inputs

Slice 750 feeds the ordinary group accumulator with heap positions
from a GIN bitmap. The accumulator still evaluates its WHERE condition,
preserves heap order for string aggregation and uses existing memory
limits. The path currently covers conjunctions with all terms served
by a single array index. Sequential scans remain available when
bitmap access is disabled.

Both PostgreSQL and Squeal reduced count(a) with a positive fuzzy
limit and recovered all 9,000 rows on the sequential path. Each
engine produced identical string_agg results for forced bitmap and
sequential scans on two array columns. The earlier slice 720 evidence
now distinguishes the 28 passing btree_gin cases from its 30-case
schedule.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/gin_fuzzy.py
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

Run pair-C2gb8G passed test_setup. Unchanged gin still needed the
dynamic PL/pgSQL query and JSON plan integration on this branch.
