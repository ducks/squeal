# Upstream tsrf prerequisite

PostgreSQL 18.7 test_setup.sql creates int8_tbl. The tsrf script references
that table in two conditional expression checks. All other relation and
operator inputs are created by tsrf or are native built-ins. int8.sql is
unnecessary because it reads the same table created in test_setup.

In separate fresh databases, both unchanged scripts passed on PostgreSQL
(pair-reference-idc7aW) and Squeal (pair-sjJRXR). Both tsrf outputs had SHA-256
`49573506a026727c3e6de0b53cb7d1122ccc5d6c17e319ba6b688560fd4de21c`.
The Squeal executable built from the slice 1025 sources in 250be44e had SHA-256
`a7d1918452418e52dee099ea789fbe2ce9abdbf93048692a5bce0c2ed567d179`.

A full schedule run still requires test_setup and tsrf to succeed together.
Reference matches carry no Squeal credit. These checks do not measure durability.

## Reproduction

Run in TMPDIR=/tmp nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
mkdir -p evidence/runs
(
set -eu
base=$(realpath .cache/core-reference)
src=$base/postgresql-18.7/src/test/regress
out=$(mktemp -d "$PWD/evidence/runs/pair-reference-XXXXXX")
echo "$out"
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --temp-instance="$out/temp" --no-locale --dbname=regression --encoding=UTF8 test_setup tsrf
)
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
cargo test --bin squeal-regress
make lint
```

All 13 runner unit tests and lint passed.
