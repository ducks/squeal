# Mixed-width integer guards in join probes

Slice 1006 restores indexed probing for integer equalities followed
by an integer-literal guard. Signed integer constants retain their
own widths after binding. Their common runtime representation permits
a safe comparison without a narrowing conversion. OID guards retain
the same-type and plain-column restrictions. Computed expressions,
fallible casts and joins above candidate limits remain unsupported.

Lint passed. All seven differential checks matched PostgreSQL, including a
constant outside the smallint range and null-extended rows. The
existing 19 operator checks also matched. A fresh in-memory Squeal
run in pair-VHWCGN passed test_setup and opr_sanity unskipped, with
unchanged PostgreSQL 18.7 SQL and expected output.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/oid_join.py
python3 tests/operator_sanity.py
make lint
set -eu
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
echo "$out"
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
target/debug/squeal --listen 127.0.0.1:$port --database regression --regress-module "$base/build/src/test/regress/regress.so" --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup opr_sanity

```
