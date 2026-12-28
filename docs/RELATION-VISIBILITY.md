# Relation discovery

Run `cargo build --bin squeal && python3 tests/relation_visibility.py` inside
`nix-shell`. All 16 observations matched PostgreSQL 18.7. The psql name
lookup compares namespace and name, omitting installation-specific OIDs.
It returns public tables only while public is visible. Unknown relation OIDs
and null arguments return SQL null. Built-in catalogs remain visible.

The parser supports binary `OPERATOR(pg_catalog.symbol)` with generic
operator precedence and C or default collation on text literals in the
C locale. The regex evaluator handles mandatory and optional groups.
Repeated groups, backreferences, user-defined operators and additional
search path entries remain unsupported. The lookup alone does not cover
the subsequent table details and constraint queries issued by psql.

Run `python3 tests/optional_regex.py` against the built server to compare
513 pattern and text pairs. A second repetition operator after an optional
group raises 2201B for invalid syntax. Valid repeated groups that the
matcher cannot evaluate raise 0A000.
