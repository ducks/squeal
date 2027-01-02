#!/usr/bin/env bash
# Development replay only. The schedule runs all of create_index before select.
set -eu
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
echo "$out"
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
"$1" --listen 127.0.0.1:$port --database regression --regress-module "$base/build/src/test/regress/regress.so" --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
export LC_ALL=C TZ=UTC
regress() {
  "$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing "$@"
}
regress test_setup int8
"$base/install/bin/psql" -X -q -U squeal_regress -h 127.0.0.1 -p "$port" -d regression -v ON_ERROR_STOP=1 <<'SQL'
CREATE INDEX onek2_u1_prtl ON onek2 (unique1) WHERE unique1 < 20 OR unique1 > 980;
CREATE INDEX onek2_u2_prtl ON onek2 (unique2) WHERE stringu1 < 'B';
CREATE INDEX onek2_stu1_prtl ON onek2 (stringu1) WHERE stringu1 >= 'J' AND stringu1 < 'K';
SQL
regress select
