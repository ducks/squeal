# Multirange catalog integration (487)

The engine now reports the companion and its array in their declared
namespace. Array resolution and regtype checks follow schema permissions.
The public catalog reads allowed under SET ROLE include pg_enum, which
psql reads to list type labels. User tables remain subject to the existing
restrictions.

```sh
cargo build --bin squeal
python3 tests/companion_catalog.py
python3 tests/multirange_owner.py --arrays
python3 tests/multirange_schema.py
python3 tests/type_visibility.py
RUST_MIN_STACK=8388608 make test
make lint
```

The pinned psql client produced identical output on both engines before
and after revoking public usage. The comparison also covers a non-public
companion, its generated array, a namespace join and qualified casts.
All 79 owner observations using temporary arrays, 73 schema observations
per layout and 33 visibility probes matched the compared fields. Both
Rust toolchains passed strict lint.

The unchanged setup, range and multirange files passed together in a
focused run. The full schedule determines the compatibility score. Some
failed expressions still return column metadata earlier than PostgreSQL.
The scope excludes general SET ROLE execution, automatic renaming of
conflicting arrays and unrestricted schema search paths.

The larger pg_type rows exceeded the fixed hstore cache allowance in
the integrated unit test. The registry now charges the actual built-in
type catalog metadata and row bytes plus 4 KiB for extension overhead.
The cache coverage assertion and all 490 active Rust tests passed, with
six ignored. All 26 Python unit tests passed.
