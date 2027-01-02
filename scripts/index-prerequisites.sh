#!/usr/bin/env bash
# Fresh, unchanged files for prerequisite audits. Never updates the compatibility score.
set -eu
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/index-audit-XXXXXX")
echo "$out"
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
export LC_ALL=C TZ=UTC
if [[ $1 == reference ]]; then
    "$base/install/bin/initdb" --no-sync -U squeal_regress -E UTF8 -D "$out/data" >"$out/init.log"
    "$base/install/bin/pg_ctl" -D "$out/data" -o "-h 127.0.0.1 -k $out -p $port -F" -l "$out/server.log" -w start
    trap '"$base/install/bin/pg_ctl" -D "$out/data" -m immediate stop' EXIT
    args=()
else
    "$1" --listen 127.0.0.1:$port --database regression --regress-module "$base/build/src/test/regress/regress.so" --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
    pid=$!
    trap 'kill "$pid" || true' EXIT
    sleep 0.5
    args=(--use-existing)
fi
shift
# A complete list beginning with test_setup selects an explicit audit
# chain. Existing callers supply only the files after create_index.
if [[ ${1-} != test_setup ]]; then
    set -- test_setup create_index "$@"
fi
cd "$out"
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port="$port" --user=squeal_regress --dbname=regression --encoding=UTF8 "${args[@]}" "$@" >run.log 2>&1 || { cat run.log; exit 1; }
cat run.log
