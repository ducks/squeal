# Upstream plancache prerequisite

PostgreSQL 18.7 plancache.sql reads int8_tbl in temporary CTAS statements
and tenk1 in a replacement view. Both tables come from test_setup. The
remaining tables, partitions, views, sequences, indexes, functions and
schemas are created by the script. There are no conditional skips.

On fresh PostgreSQL (pair-reference-l7Ud3c) and Squeal (pair-MeN8j4),
pg_regress passed both unchanged scripts. The plancache output SHA-256
in each case was
`a6ea640a4c999194e99d7b27b41b920e4f4384c90d9f68f49e4bc0fe8a6f2964`.
The Squeal server SHA-256 was
`e7d59049b4332d6a662fc67a645ed3fbf8cc1e12088397c4df36ea3d866ed021`.
It was built from local integration 937f7a76 with the slice 856 SQL
changes. This audit can be reproduced after merging 810 through 815
and 850 through 856. This is a focused comparison. The full schedule
still requires a successful setup and matching plancache output in
that same run. It gives no durability evidence.

## Reproduction

Run in nix-shell from the repository root.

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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --temp-instance="$out/temp" --no-locale --dbname=regression --encoding=UTF8 test_setup plancache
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup plancache >run.log 2>&1 || test $? = 1
cat run.log
)
cargo test --bin squeal-regress
make lint
```

All 12 runner unit tests and lint passed.
