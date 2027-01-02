# Compression fixture audit

The scalar function in compression.sql uses fipshash(text), created
by test_setup. Other relation and routine definitions are local to
compression.sql. The neighboring compression_pglz file is independent.

Fresh replay pair-LNi4hP on 99b2d03f plus the audit passed both files
in the command below. The output matched compression_1.out byte for
byte. This is the pinned no-LZ4 alternative. Squeal still lacks LZ4
and mixed-policy compression projection across inherited heaps.
The harness passed all 14 tests. Lint passed.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt --check
cargo test --bin squeal-regress
cargo build --bin squeal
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup compression >run.log 2>&1
cat run.log
cmp "$src/expected/compression_1.out" results/compression.out
cd -
make lint
```

Only the full schedule establishes an additional qualified pass.
