# Builtin procedure descriptions

The new index property functions and trigger functions need matching pg_description
rows. Regenerated the catalog against PostgreSQL 18.7. This added 19 comments.
All 2806 descriptions and eight catalog queries matched. Lint passed.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo build --bin squeal && python3 tests/catalog_descriptions.py --write && cargo build --bin squeal && python3 tests/catalog_descriptions.py && make lint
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup opr_sanity >run.log 2>&1 || test $? = 1
cat run.log
```

Run the second script starting at set -eu with target/debug/squeal as its first
argument. The focused test_setup and opr_sanity run passed both unchanged files.
Only a complete schedule run can confirm recovery in the compatibility score.
The generator covers the exposed builtin inventory. Trigger execution is separate.
