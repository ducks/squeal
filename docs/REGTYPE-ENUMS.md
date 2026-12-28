# Catalog type identities and enum functions

Spec 107 implements regtype (OID 2206) for built-in and public enum types.
Named input uses the SQL type parser and active search path. Numeric input
keeps unregistered OIDs. Output uses catalog-visible SQL spelling and
qualifies public enums when their schema is outside the search path.

New enums reserve a scalar type OID, array type OID, and one OID per label.
These identities follow the rollback-safe type allocation path. pg_enum
uses declaration order, and pg_type links each generated array to its
element. Older stored definitions lacking these additional identities still
support scalar operations. Operations requiring a missing identity fail
explicitly.

The enum_first, enum_last and enum_range functions resolve argument types
even for NULLs. The two-argument range includes both endpoints. NULL bounds
are open, and reversed ranges are empty. Array results carry the catalog's
array OID. ALTER TYPE and DROP TYPE remain unsupported.

## Verification

Run `cargo build --bin squeal && python3 tests/regtype_enums.py` after
preparing the pinned PostgreSQL 18.7 reference. All 61 observations matched,
including catalog-relative checks for the OIDs assigned by each server and
a restart check retaining native identities. The unchanged enum regression
still fails. Its first difference is the first ALTER TYPE ADD VALUE.

Text and binary enum array parameters round-tripped with each server's
element OID. The comparisons include MIN and MAX by declaration order.
`make lint test` and `python3 tests/enum_storage.py` passed, along with
the targeted catalog and enum protocol cases from `make test-sql`.

For the standalone diagnostic set REF to the pinned PostgreSQL reference
build and PORT to the port of a fresh Squeal server in database regression.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing enum
```
