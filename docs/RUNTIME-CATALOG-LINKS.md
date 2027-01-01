# Shell type and prefix operator links

Slice 700 fixes two missing relationships detected by PostgreSQL's
oidjoins audit after earlier DDL. An incomplete base type now references
shell_in (2398) for input. The old value 2306 identifies pg_stat_get_slru
in 18.7. A user-defined prefix operator can reference factorial(bigint)
even though the pinned bootstrap operator catalog has no such operator.
The generator now includes that function and its description.

## Reproduction

Run inside nix-shell with the PostgreSQL 18.7 regression and reference
kits. The second build includes the regenerated description.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
python3 tests/catalog_link_data.py --write
cargo build --bin squeal
python3 tests/catalog_descriptions.py --write
cargo build --bin squeal
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"].replace("test_setup insert insert_conflict", "test_setup create_type create_operator oidjoins"))')
bash -c "$focused_script" bash target/debug/squeal
for f in catalog_link_data catalog_descriptions catalog_links routine_languages
do
    python3 tests/$f.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 cargo test system_catalogs
```

## Results

Before these fixes the four-file diagnostic on the conversions branch
reproduced all six warnings seen in full run
1798846514464392564-2783291-squeal. Three shell types lacked valid
input procedure links and three operators lacked factorial links.
With the fixes, test_setup, create_operator and oidjoins passed unchanged.
The catalog differential matched 55 observations, including the audit
with both object types present before and after restart.
Lint, generated metadata checks, 2,785 builtin descriptions and the
routine language comparison passed.

The create_type file still differs. This focused diagnostic does not
establish a full-schedule score.
