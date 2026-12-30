# Sampling heap pages and tuples

Slice 561 implements SYSTEM and BERNOULLI on native tables. A percentage
is coerced to real and converted to a 64-bit cutoff so that 100 percent
includes every 32-bit hash. REPEATABLE uses the hash of a double precision
value. An unseeded scan draws a seed once and keeps it for lateral rescans.
SYSTEM hashes a logical heap block and seed. BERNOULLI also includes the
tuple offset. Heap allocation now respects fillfactor and preserves existing
tuple positions across fillfactor changes.

The executor samples inherited rows before projection. It also handles
lateral rescans producing all columns or a count, a single integer USING
key on a full join of derived relations, and a correlated integer grouping
key. The full join retains qualified keys alongside the merged key.
Unordered sampling groups can use a hash index. An ascending grouping
order sorts rows before accumulation. EXPLAIN uses those same choices.
Stored view definitions can retain sample expressions.

## Verification

Unchanged PostgreSQL 18.7 `test_setup` and `tablesample` passed together
on a fresh in-memory Squeal server. They also passed on a separate fresh
PostgreSQL cluster. The prerequisite supplies `tenk1`, `person` and the
inherited `emp`, `student` and `stud_emp` rows. The sample tables, views
and cursor are created in the script itself. Qualification in the full
schedule is tracked separately.
Both generated `tablesample.out` files and the pinned expected file had
SHA-256 `5c69a8fd81cbe076d4f6a984d02dff177fd625489bab18a2e31fbd4183dff7bb`.

The focused test compared 22 results or SQLSTATEs with PostgreSQL and
repeated the comparisons after restarting Squeal. It covers a different
fillfactor and row width, deletions, changed storage settings, nonzero
seeds, lateral inputs, duplicate join keys and a persisted sampled view.

The spec validator, Rust formatter, Clippy with warnings denied and
`git diff --check` passed through `make lint`.

Run inside `nix-shell` with both pinned reference builds available.

```sh
cargo build --bin squeal
python3 tests/table_sampling.py
make lint
```

The following two commands used the same pinned regression sources. Run
each script from the repository root in its own shell.

### In-memory Squeal

```sh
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
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup tablesample
```

### Reference PostgreSQL

```sh
set -eu
base=$(realpath .cache/core-reference)
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-reference-XXXXXX")
echo "$out"
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --temp-instance="$out/temp" --no-locale --dbname=regression --encoding=UTF8 test_setup tablesample
```

## Limits

Sample membership depends on logical heap addresses. Wider TOASTed rows,
page reuse, updates and vacuum can produce a different layout from
PostgreSQL. Unseeded scans use Squeal's random source. The executor
retains its row, memory and lateral candidate limits. Custom sampling
methods, unrestricted lateral subqueries and general FULL JOIN USING
remain unsupported. EXPLAIN and view pretty printing cover bounded
expression and plan shapes. The paired regressions do not establish
crash durability, isolation or operational readiness.
