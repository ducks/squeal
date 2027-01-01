# Integer BRIN page ranges

Slice 655 adds single-column minmax summaries for smallint, integer and
bigint. Each live tuple contributes to the range identified by its heap
block divided by pages_per_range. The default is 128 pages. Explicit
values from 1 to 131072 are preserved by pg_get_indexdef. The same page
layout is available to timestamp indexes with an explicit range size.
Older timestamp definitions retain their existing 128-row groups.

Summaries store the minimum and maximum and record NULL membership.
Appends stage growth within the catalog budget. Sparse heap updates and
deletes rebuild the summaries using the current TIDs. Recovery checks
the bounds, NULL flags and range identifiers against the restored rows.
An integer comparison against a constant can build a lossy bitmap of
candidate groups. The executor rechecks every candidate using the original
predicate. The planner prefers sequential scans when at least half of
the groups are candidates and sequential scans are enabled.

## Verification

Run inside nix-shell at the repository root with the pinned 18.7 reference
installation and test fixtures. The comparison covers both WAL layouts,
restart, SQL errors, rollback, index definitions, clustered and unclustered
plans, NULLs and integer extrema.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin.py
python3 tests/brin_integer.py
RUST_MIN_STACK=8388608 cargo test --bin squeal brin
make lint
```

The focused diagnostic used the following script with
`bash /tmp/brin655.sh target/debug/squeal`. The same script ran against
the preceding build for comparison.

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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup brin brin_bloom brin_multi >run.log 2>&1 || test $? = 1
cat run.log
```

Lint and all three BRIN unit tests passed.
All 30 existing timestamp observations and 47 integer observations per WAL
layout matched PostgreSQL. The unchanged test_setup passed. Counting added
and removed lines without file headers using `diff -U0`, brin fell from
143 to 121, brin_bloom from 117 to 96 and brin_multi from 254 to 233.
All three still fail. No additional upstream pass is claimed.

## Limits

This is a coverage heuristic over live ranges. It does not model the full
PostgreSQL cost estimator. Dense heap tuple locations are reconstructed
when needed, so bitmap scans can still visit every row location. Only one
simple integer condition can drive a BRIN scan. Manual summarization,
Bloom and minmax-multi operator classes, multicolumn BRIN indexes and
the procedural verification loops in the upstream files remain gaps.
