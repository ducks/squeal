# Query diagnostics

Run `cargo build --bin squeal && python3 tests/query_errors.py` in the Nix shell. Thirteen SQLSTATE, message and character-position comparisons matched PostgreSQL 18.7, including a Unicode comment, quoted identifiers and four row locking strengths.

SELECT and DELETE target positions travel with parsed relation names. Serialization, equality and ordering ignore locations. Grouping with a locking clause raises a feature error. Empty grouping sets and row locks still have no execution support. This covers individual diagnostics and makes no whole-file claim.
