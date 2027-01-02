# Upstream misc prerequisite

The PostgreSQL 18.7 test_setup script supplies onek and onek2 for UPDATE
and text COPY, plus person, emp, student and stud_emp for inherited scans,
binary COPY and regression functions. Other relations and routines in misc
are local to that script. The regression module and scratch directory come
from the harness.

The unchanged test_setup and misc scripts passed in fresh PostgreSQL
(pair-reference-1g0J5F) and Squeal (pair-fbEjRD) databases. The misc outputs
were byte-identical with SHA-256
`13cf65552e0e3ed68dea56a55c0620c6d936f935fad08dc63eab89dbc60047e2`.
The Squeal binary for the combined stack through 1044 had SHA-256
`d4278d23c0184c2b03121d235cbb54e7841f35383cc72e6d13a6a6deacbbaf28`.

Full schedule credit still requires passing test_setup and misc in the same
Squeal run. The PostgreSQL run is separate evidence. Neither result measures
durability or isolation.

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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --temp-instance="$out/temp" --no-locale --dbname=regression --encoding=UTF8 test_setup misc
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup misc >run.log 2>&1 || test $? = 1
cat run.log
)
cargo test --bin squeal-regress
make lint
```

All 14 runner unit tests and lint passed.
