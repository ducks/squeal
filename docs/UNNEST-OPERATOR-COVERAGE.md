# Unary operator comparison coverage

The earlier unnest_operators comparison accidentally repeated the grouping key suite. The original unchanged tsrf run exercised operator creation and expansion. This correction independently compares two different unary operators, null elements, arithmetic, lockstep series and operator removal after restart.

## Verification

Inside `TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell` run

```sh
cargo build --bin squeal
python3 tests/unnest_operators.py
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup tsrf >run.log 2>&1 || test $? = 1
cat run.log
)
make lint
```

All 13 operator comparisons matched per WAL layout, including drops after recovery. Unchanged test_setup and tsrf passed with lint.

## Limits

This covers the polymorphic array signature. Other set-returning operator functions remain outside these checks.
