# Pseudo-type catalog coverage

The PostgreSQL 18.7 generator selects all pg_catalog pseudo-types and
registers their input routines alongside the existing output and binary
support metadata. Input functions already registered by the executor
retain their existing identities. The extra support entries include
shell_in and range_gist_union. Catalog lookup now resolves the quoted
polymorphic type "any" and derives unknown, void, record and internal
from the same descriptors as other catalog-only types. List membership
compares regtype with oid through numeric OID equality.

The expanded pg_type inventory has 203 built-ins, including all 26
pseudo-types. The comparison checked input, output, receive and send
routine references, lengths, elements and companion arrays. Seven
unchanged opr_sanity queries matched, covering internal, polymorphic
results and cstring argument and result functions. The complete upstream
file still needs additional routine, operator and catalog support.

These identities do not implement storage codecs, GiST unions or
arbitrary pseudo-type invocation. Native checks verify that calls to
shell_in, anynonarray_in and internal_in fail explicitly.

Run in the Nix shell with the pinned PostgreSQL reference installed

```sh
python3 tests/type_metadata.py --write
cargo build --bin squeal
python3 tests/type_metadata.py && python3 tests/type_sanity.py
python3 tests/correlated_exists.py && python3 tests/in_subqueries.py
python3 tests/type_visibility.py && python3 tests/routine_languages.py
python3 tests/type_discovery.py && python3 tests/reg_aliases.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

On this branch 89 type comparisons covered 203 types and 322 generated
support routines. The additional comparisons covered 42 EXISTS and
membership observations, 69 subquery checks, 35 visibility checks, 704 built-in and seven
user routine descriptors across restart, 203 type discovery rows and
66 registered alias observations. Strict lint passed and 480 Rust tests passed with six ignored.

A separate focused pg_regress run matched test_setup, expressions and
type_sanity and failed opr_sanity with 13 additional ERROR lines. This
run gives no standalone or full-schedule pass credit. Reproduce it with
a free loopback port and the pinned core reference build

```sh
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
target/debug/squeal --listen 127.0.0.1:$port --database regression \
    --regress-module "$base/build/src/test/regress/regress.so" \
    --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
LC_ALL=C TZ=UTC "$base/build/src/test/regress/pg_regress" \
    --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" \
    --expecteddir="$src" --dlpath="$base/build/src/test/regress" \
    --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression \
    --encoding=UTF8 --use-existing test_setup expressions type_sanity opr_sanity
```
