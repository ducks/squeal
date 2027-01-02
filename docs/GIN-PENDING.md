# GIN pending rows

Slice 723 gives array GIN indexes a durable queue of heap positions
awaiting cleanup. The queue references the same canonical sorted postings
used for integrity checks and WAL recovery. Inserts charge pending entries
to packed pages, grouping all keys for the same heap row, and flush on
the index's configured limit. Fastupdate off bypasses staging for future
inserts. VACUUM and gin_clean_pending_list release staged rows.

This is a logical queue. Squeal does not store PostgreSQL page images.
Packed size estimates target common small int4 array entries. Very large
entries and mixed-width tuples can differ. Cleanup is supported in a
standalone SELECT, including comparisons and NULL checks. Separate pending
search and bitmap planning are follow-up work.

## Validation

From nix-shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0,
run the commands below.

```sh
cargo build --bin squeal
python3 tests/gin_pending.py
make lint
RUST_MIN_STACK=8388608 make test
focused_script=$(mktemp)
cat >"$focused_script" <<'EOF'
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup gin >run.log 2>&1 || test $? = 1
cat run.log
EOF
bash "$focused_script" target/debug/squeal
```

Both WAL layouts matched 30 PostgreSQL observations each, including
cleanup, temporary indexes, invalid options, rollback and restart.
Focused run pair-HlP1EZ passed test_setup. Unchanged gin still failed
on the bulk series limit, bitmap plans, gin_fuzzy_search_limit and
dynamic query support.
