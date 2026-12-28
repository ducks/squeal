# Box exclusion

An immediate EXCLUDE USING gist constraint on one box key supports the
overlap operator and optional integer INCLUDE payloads. Staged inserts,
updates and recovery validate non-null keys through a packed spatial tree.
A conflict discards the staged write and reports SQLSTATE 23P01.
Arbitrary operators, delayed checks, predicates and NaN keys remain unsupported.

Run `cargo build --bin squeal && python3 tests/gist_exclusion.py` to compare
17 observations with PostgreSQL 18.7, including recovery on native restart.
The pinned standalone `pg_regress index_including_gist` passed unchanged.
