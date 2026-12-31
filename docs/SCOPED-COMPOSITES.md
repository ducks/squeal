# Schema-qualified composite columns (589)

A table can store an explicitly cast ROW of a named composite type. The
descriptor accepts scalar fields including JSONB. The type, associated
relation and transient array each have their own identity. A schema rename
preserves those identities. Explicit type references honor schema USAGE
and CREATE TYPE checks CREATE on its target schema. A role can drop its
own composite without CASCADE.

Recovery rebuilds each record from its typed fields. It rejects invalid
scalar values, oversized records and fields inconsistent with the column
descriptor. The reader's DateStyle and float settings control rendering.

## Checks

Run in the Nix shell with the pinned PostgreSQL 18.7 reference build.

```sh
cargo build --bin squeal
for t in scoped_composites composite_arrays composite_ranges multirange_schema multirange_names multirange_owner typed_tables; do
    python3 "tests/$t.py" || exit 1
done
RUST_MIN_STACK=8388608 cargo test --bin squeal sql::record::
make lint
```

The scope test uses the first four unchanged statements of stats_import.sql.
It compares rows, SQLSTATEs and command tags with PostgreSQL before and
after restart on append and preallocated storage. It also checks type name
collisions across schemas, schema rename, rollback, catalog rows,
permission errors, dependencies and non-null stored rows alongside NULL.

The seven scripts matched all 642 observations, including 59 new ones on
each storage layout. Both record unit tests passed, including rejection of
invalid scalar values, descriptor changes and oversized field counts. Lint passed.

For an isolated run against a fresh in-memory Squeal server, use the
following commands from the same directory. This records diagnostic gaps
and returns a nonzero status while stats_import differs.

```sh
set -eu
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
echo "$out"
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
"$PWD/target/debug/squeal" --listen 127.0.0.1:$port --database regression --regress-module "$base/build/src/test/regress/regress.so" --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing stats_import
```

## Limits

Explicitly qualify types outside public. Nested composites, stored arrays
of composites, textual record input and DROP SCHEMA CASCADE through
composites remain unsupported. The full stats_import file still fails at
pg_restore_relation_stats. Relation and column statistics imports, lock
inspection and histogram catalogs remain separate work.
