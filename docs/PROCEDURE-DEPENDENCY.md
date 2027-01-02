# Upstream create_procedure prerequisite

The INOUT argument of ptest4c is int8_tbl. PostgreSQL 18.7 test_setup
creates that table with two int8 columns. The remaining procedure tests
use builtins and locally created objects including cp_test, cp_testfunc1,
the ptest routines and regress_cp_user1. The psql discovery queries
match on fresh databases containing only the setup state.

Both unchanged files passed pg_regress on a fresh PostgreSQL 18.7 instance
(pair-reference-zydqAw) and independently on Squeal at 8ce1dad7
(pair-yejXzE). Both create_procedure results have SHA-256
`6ee43184196a9165943b53785a1c558723989b3142e5bc0d1cccbcbe5cb2ce54`.
The Squeal server SHA-256 was
`df05232b27983ac5e9cc86b5d262db146843dc2c586c01bfda07663b66c53922`.

The runner still requires an exact match and a passing test_setup in each
completed schedule. These focused comparisons establish prerequisites
only. Full-schedule qualification and durability remain separate.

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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --temp-instance="$out/temp" --no-locale --dbname=regression --encoding=UTF8 test_setup create_procedure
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup create_procedure >run.log 2>&1 || test $? = 1
cat run.log
)
cargo test --bin squeal-regress
make lint
```

All 11 runner unit tests and lint passed.
