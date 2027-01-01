# Conditional object deletion

Slice 658 routes single-target conditional drops through ordinary statement
execution. Missing objects produce notices subject to client_min_messages.
Dependencies, ambiguous function signatures and wrong relation kinds remain
errors. Role lists check temporary ownership and privileges for each member
and apply removals to one staged catalog. FORCE can only address catalog-only
databases, which cannot have connected clients.

## Verification

Run these commands from the root inside nix-shell with the pinned 18.7 build.

```sh
cargo build --bin squeal
python3 tests/conditional_drop.py
python3 tests/aggregate_ddl_errors.py
python3 tests/security_labels.py
python3 tests/role_membership.py
make lint
RUST_MIN_STACK=8388608 make test
```

The unchanged upstream probe used the following shell script with
`target/debug/squeal` as its first argument.

```sh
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing drop_if_exists >run.log 2>&1 || test $? = 1
cat run.log
```

All 49 conditional-drop observations matched in each WAL layout, including
notice SQLSTATEs, rollback and restart. The related suites passed 22
aggregate, 57 security label and 51 role membership checks. Lint passed.
512 Rust and 26 Python unit tests passed with six ignored Rust tests.
The unchanged drop_if_exists diff decreased from 414 to 223 added and
removed lines excluding file headers. The file still fails.

## Limits

Multiple conditional table and function targets are rejected. Missing argument
types can still fail during parsing. Qualified collations, integer domain
constraints, conversion and text search DDL, operator families, procedures,
built-in trigger functions and additional rule actions remain gaps. This
focused run cannot establish a new schedule score.
