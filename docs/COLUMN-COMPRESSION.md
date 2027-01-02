# PGLZ column compression

CREATE TABLE records explicit PGLZ methods on text, varchar and bytea
columns. The heap layout uses measured PGLZ output for large extended
fields. The default search stops after 1024 bytes without a match and
requires at least 25 percent savings. Raw row values remain available
to evaluation and recovery. Multi-attribute TOAST decisions and historical
per-row compression identifiers remain incomplete.

Both WAL layouts matched ten PostgreSQL observations, including physical
allocation for 72 large repeated values and metadata after restart.
Focused pg_regress passed test_setup and compression_pglz in pair-B6GMZh.
compression still differs on function calls, ALTER and related DDL.
The server has no LZ4 codec and raises the unsupported-feature error.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/column_compression.py
(
set -- target/debug/squeal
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup compression_pglz compression >run.log 2>&1 || test $? = 1
cat run.log
)
make lint
```

Lint passed. Full server units are tracked in the integration run.
