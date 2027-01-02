# Approximate GIN searches

Slice 746 adds the gin_fuzzy_search_limit session setting to array GIN
bitmap scans. Default zero keeps full results. For positive limits, the
rarest non-pending posting count must exceed the total search-entry
budget before sampling. Each scan uses a fresh random hash to sample the
combined heap positions. The canonical postings include all queued
updates and their pending positions bypass sampling. A flush makes
these entries eligible for approximate retrieval.

This uses exact posting counts and one final bitmap sample. PostgreSQL
estimates posting tree sizes and samples individual entries, so results
and distributions can differ, especially for multiple predicates.
Empty-array containment remains exact.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/gin_fuzzy.py
python3 tests/gin_array_bitmap.py
python3 tests/gin_pending.py
python3 tests/gin_array_columns.py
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

PostgreSQL and Squeal both returned 9,000 pending hits, one rare
conjunction result and all 9,000 hits with the setting disabled.
After cleanup with limit 500, one run returned 387 and 505 sampled
rows respectively. All three companion suites matched both WAL layouts.
Pair-6K9JDu passed test_setup. The unchanged gin comparison differs
only at dynamic PL/pgSQL function declarations and the resulting
lateral EXPLAIN JSON comparison.
