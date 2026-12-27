# User-defined ranges

The supported public-schema declarations include both forms in
PostgreSQL 18.7 test_setup.sql.

~~~sql
CREATE TYPE float8range AS RANGE (subtype = float8, subtype_diff = float8mi);
CREATE TYPE textrange AS RANGE (subtype = text, collation = "C");
~~~

The type names are user-supplied. The float8 subtype also works without
a difference function. Text requires explicit C collation and uses byte
ordering. PostgreSQL range syntax distinguishes missing bounds from
empty strings. Text output quotes special characters and doubles embedded
quotes and backslashes. Both text input and stored canonical text are
bounded to 64 KiB so the recovery parser can always read a stored value.

The existing user type registry assigns a distinct OID to each declaration
and shares its 128-type limit between enums and ranges. Transaction rollback
discards the definition while preserving the OID reservation. Recovered
columns must match the registered range identity and subtype. Both text
and binary extended-query parameters use that identity.

The type appears in pg_type with input function range_in and type category
code r in typtype. The pg_range relation exposes rngtypid, rngsubtype,
rngcollation and rngsubdiff. The difference function is metadata for
index support. This slice excludes range index support, constructors,
custom support functions, user range arrays and multiranges.

## Verification

Run with the pinned PostgreSQL installation in the Nix shell.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/user_ranges.py
python3 tests/discovery_ranges.py
python3 tests/enum_storage.py
~~~

The focused test compares 41 observations per WAL layout across catalog
metadata, subtype validation, malformed bounds, quoted and empty text,
float infinities, NaN, rollback, wire values and restart. It resolves
each server's local OIDs and verifies returned field identities.
