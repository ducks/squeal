# Mixed-width BRIN integer ranges

Minmax and minmax-multi compare all three integer widths in a common
signed representation. The planner accepts a literal of a different width
without narrowing it to the indexed column. Heap rechecks are unchanged.

Both WAL layouts matched 137 widening observations, including forced
bitmap plans and out-of-domain inequalities. The focused pg_regress run
in evidence/runs/pair-VqWbIQ passed test_setup, brin, brin_bloom and
brin_multi. create_index still differs independently. The suite used
the pinned pg_regress harness against a fresh server with these tests
in order. Unary expression folding such as a negative literal followed
by an explicit cast remains outside this change.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_widening.py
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup create_index brin brin_bloom brin_multi >run.log 2>&1 || test $? = 1
cat run.log
)
make lint
```

Lint passed. Full server units are tracked in the integration run.
