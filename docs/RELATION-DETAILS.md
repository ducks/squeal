# Relation details

Run `cargo build --bin squeal && python3 tests/relation_details.py && python3 tests/catalog_oid_indexes.py`
in `nix-shell`. PostgreSQL 18.7 and Squeal matched on 13 observations of
access methods, table changes, check counts, foreign key triggers and view
rules. The OID index probe covers 15 catalogs including pg_am and pg_enum.

pg_am exposes built-in identities, names and kinds from the pinned catalog.
These are identifiers for inspection. Method handlers and extension methods
are omitted. Some methods, including GiST and SP-GiST, cannot be created.
pg_class reports the current index and trigger definitions. PostgreSQL can
retain stale flags after a drop. There are no separate TOAST relations,
partitions, row security policies, typed tables or temporary tables in this
slice. The test uses the psql regtype cast. Full psql column and constraint
descriptions require further queries.
