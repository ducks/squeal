# Prerequisites for errors.sql

PostgreSQL 18.7 test_setup creates and populates emp, student and the child stud_emp. The errors script relies on their names and inherited columns. Its other statements use system catalogs, built-in types, operators and functions, intentionally missing names, and malformed syntax. It has no dependency on successful user-defined aggregates. Its schedule group runs create_aggregate concurrently.

To isolate the dependency, build Squeal and the pinned reference first. In the Nix shell, run the following from the checkout with an unused loopback port.

```sh
set -eu
cargo build --locked --bin squeal --bin squeal-regress
cargo test --bin squeal-regress
base=$PWD/.cache/core-reference
src=$base/postgresql-18.7/src/test/regress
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup errors >run.log 2>&1
cat run.log
```

Both files matched their unchanged expected output and the ten runner unit tests passed. This audit requires successful setup, including its transitive qualification. The error probes exercise rejected statements. They provide no evidence of support for successful aggregate DDL or execution of locking reads.

The first full schedule after integration exposed a difference masked by the isolated run. An earlier view over emp caused three rejected renames to report a dependency error. Name validation now completes across the hierarchy before dependency checks and publication. The same protections still apply to changes that would require rewriting a view.

Run `cargo build --bin squeal && python3 tests/relation_rename.py && python3 tests/inherited_columns.py` in the Nix shell. With a dependent view present, 70 rename observations and 136 inherited-column checks matched in each storage layout. Recovery also rejected inconsistent inherited positions.
