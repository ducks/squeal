# Lateral spatial index rescans

Slice 805 binds lateral references to values provided by earlier
sources. Scan parameters are refreshed for each outer row. An ascending
point-distance key from an outer box corner can drive a GiST rescan
using an independent LIMIT for each input. Predicate evaluation remains
part of each rescan. EXPLAIN currently handles a two-source VALUES and
indexed-table plan with direct columns. The parser accepts the terminal
CROSS JOIN LATERAL form and comma-separated lateral subqueries.
Externally parameterized or deeply joined lateral queries remain outside
this slice.

Both WAL layouts matched 19 PostgreSQL observations with different
box corners, near and distant regions, index plans and restart.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/lateral_spatial.py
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

Run pair-czAdbp ran gist directly. The lateral plan and six result rows matched.
Index options, multi-index drops and multi-key scans were not available
on this branch.
