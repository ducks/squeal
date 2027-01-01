# System catalog links

Slice 661 extends the catalog snapshots used by ordinary SELECT statements.
The pinned PostgreSQL 18.7 bootstrap contributes language and text search
metadata, shared role and object descriptors and procedure signatures
referenced by operators, access methods, ranges, languages and text search.
The generator follows support function links recursively. Existing native
procedure definitions take precedence. Catalog visibility alone does not
make a procedure executable.

The pg_class and pg_attribute snapshots include the added system tables,
their primary indexes and their TOAST relations. The pg_type inventory
includes the pg_statistic row type and its companion array. In an
intermediate run the unchanged audit detected a dangling reference from
pg_statistic_ext_data.stxdexpr to that array.

Dynamic catalog projections derive links from the current sequences,
partitions, triggers, privileges, role settings, foreign data wrappers,
servers and foreign tables. The constraint catalog resolves equality
and exclusion operators from the operand types. The existing system
catalog OID validation covers the new tables with OID columns.

## Reproduction

Run from the repository root inside the Nix shell. Reference clusters
and the core regression kit must match upstream.toml. Regenerate the
bootstrap metadata with these commands. The description generator uses
the built server to determine the exposed procedure inventory.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
python3 tests/catalog_link_data.py --write
python3 tests/bootstrap_catalog.py
python3 tests/type_metadata.py --write
cargo build --bin squeal
python3 tests/catalog_descriptions.py --write
```

Verify with these commands.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
make lint
RUST_MIN_STACK=8388608 make test
for t in catalog_link_data catalog_foreign_keys catalog_links catalog_descriptions routine_languages operator_sanity operator_procs operator_catalog type_sanity catalog_sanity toast_catalog catalog_oid_indexes catalog_acl_arrays constraint_catalog index_column_classes catalog_vectors publication_catalogs role_membership default_privileges role_search_path foreign_ddl hash_partitions partition_keys
do
    python3 "tests/$t.py" || exit 1
done
```

For a focused diagnostic use this schedule containing the first two
upstream test groups and five unchanged catalog checks. It does not
establish a full schedule count.

```sh
set -eu
base=$(realpath "$PWD/.cache/core-reference")
src=$base/postgresql-18.7/src/test/regress
mkdir -p evidence/runs
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
echo "$out"
mkdir -p "$out/results"
head -24 "$src/parallel_schedule" > "$out/first-group"
echo "test: type_sanity opr_sanity misc_sanity sanity_check oidjoins" >> "$out/first-group"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
target/debug/squeal --listen 127.0.0.1:$port --database regression --regress-module "$base/build/src/test/regress/regress.so" --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" --inputdir="$src" --outputdir="$out" --expecteddir="$src" --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing --schedule="$out/first-group" >run.log 2>&1 || test $? = 1
cat run.log
```

A second diagnostic ran just test_setup and oidjoins three times.
This command uses the checked-in isolated harness from milestone 649.

```sh
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup oidjoins"))')
for n in 1 2 3
do
    bash -c "$focused_script" bash target/debug/squeal
done
```

## Results

Lint passed. The unit suite passed 512 Rust and 26 Python tests, with six Rust tests ignored.

All 46 unchanged files in the focused run passed. Each isolated run
also passed both files. All 23 related Python suites passed. Of these,
tests/catalog_links.py matched 49 observations. It runs the complete
catalog audit before and after restart on a database with user objects,
including foreign keys, a trigger, a sequence, a foreign table, privileges
and a partitioned table.

## Limits

Projection coverage is limited to the available descriptors. Trigger,
wrapper, server, membership and default privilege OIDs are snapshot-local.
They may change after unrelated DDL. Membership grantor history is not
stored. The projection uses the bootstrap administrator as grantor.
Tablespaces, extensions and wrappers use the bootstrap owner. PostgreSQL's
internal constraint triggers have no corresponding rows because Squeal
checks foreign keys directly. Empty object catalogs describe unsupported
DDL such as subscriptions, transforms, security labels, extended statistics
and user mappings. The audit checks links in Squeal's represented
objects and does not establish full PostgreSQL system catalog parity.
