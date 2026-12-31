# Schema-qualified domains

A qualified domain uses the same namespace key as a qualified composite
type. The catalog stores a domain OID and an array OID. Table columns keep
the domain identity while conversions and storage use the base type.
The type registry also supports plain domains over tsvector.

The focused comparison runs the original domain definitions, table creation
and inserts from the PostgreSQL 18.7 stats_import regression, including its
to_tsvector expression. It also checks duplicate names, schema isolation,
USAGE restrictions on type and regtype lookup, dependencies, catalog base
types, casts and stored rows. All 32 observations matched per WAL layout
through restart. All ten existing comparison suites below and lint passed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/scoped_domains.py'
TMPDIR=/tmp nix-shell --run 'for t in domain_equality domain_functions domain_range_subtype enum_domains information_domains int_array_domains multirange_domains range_domains varchar_domains scoped_composites; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp nix-shell --run 'make lint'
```

The comparison orders integer domain keys by casting to integer. General
ordering of domain values, arbitrary domain constraints, unqualified lookup
in custom search paths and schema cascade through registered user types
remain outside this slice. Domain administration retains the bootstrap
role restriction. This work does not implement statistics import or
claim a whole-file upstream pass.
