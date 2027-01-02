# FunctionCall recovery

Validate the bounded argument list, lengths and format codes before
returning SQLSTATE 0A000 for unsupported fast-path invocation. Fail the
active transaction and deliver ReadyForQuery directly. No SQL function
is invoked and large object storage remains unsupported.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/function_call.py && make lint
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup largeobject >run.log 2>&1 || test $? = 1
cat run.log
```

The wire test compared session status, failed-block behavior, savepoint
rollback and continued queries with PostgreSQL 18.7. For a missing large
object PostgreSQL returns 42704 while Squeal reports unsupported execution.
Four malformed frames returned 08P01 and preserved the connection. Lint
passed. Running the script from set -eu with target/debug/squeal as
argument passed test_setup. The unchanged largeobject file reached its
final cleanup but still differed.
