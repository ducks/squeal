# CHECK function references in pg_constraint

BRIN operator tables compare array cardinalities. The catalog previously
used a separate expression walker that stopped at a function call. One
such stored expression therefore broke every query of pg_constraint,
including unrelated foreign key checks in oidjoins.

Constraint naming and conkey now share one traversal that preserves
first-reference order and removes duplicate column references. The
catalog maps each reference to the current physical attribute number.
Constraint definitions can also render cardinality applied to an array.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in check_function check_names check_storage constraint_catalog partition_checks
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

Run this script with `bash focused.sh target/debug/squeal` from the worktree.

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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup brin_bloom oidjoins >run.log 2>&1 || test $? = 1
cat run.log
```

On the unmodified main binary the sequence above passed test_setup, then
failed brin_bloom and oidjoins. The latter reported an unsupported CHECK
column reference. With this change test_setup and oidjoins pass. brin_bloom
still differs on EXPLAIN and a missing index in this reduced schedule.

Both WAL layouts matched 22 CHECK function observations each, and all
four related suites and lint passed. The unit run on this branch based
on a0888cd9 passed 506 Rust cases with six ignored and one failed, the
prepared-statement snapshot budget case at prepared_statement_tests.rs
line 168. Slice 715 addresses this separately on main. The failure stopped
the remaining unit suites on this branch.

## Limits

The supported immutable CHECK grammar is unchanged. Function references
are metadata for accepted expressions. This does not extend the set of
functions that can be used in a CHECK.
