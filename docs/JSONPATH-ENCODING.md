# JSONPath encoding

The SQL type jsonpath has OID 4072, array OID 4073 and input function
jsonpath_in with OID 4001. Scalar binary messages contain version byte 1
followed by UTF8 text.

~~~sql
SELECT '"\ud83d\udc36"'::jsonpath;
SELECT 'strict $.item."Copyright \u00a9".*'::jsonpath;
~~~

The first expression returns a quoted dog character. The second preserves
strict mode and the wildcard, quotes the item name and decodes the
copyright sign. Explicit lax mode renders like the default mode.

The parser handles string, boolean, null and decimal scalars, a root or
variable, and quoted or unquoted object members. Adjacent Unicode escapes
are validated together so that malformed suffixes and mismatched UTF16
surrogates report PostgreSQL diagnostics. Escaped NUL cannot become text.
The existing scalar input and output limits are 1 MiB each.

Array accessors, predicates, path evaluation and SQL_ASCII databases
remain outside this slice. Binary exchange is limited to individual
JSONPath values.

## Verification

Run in the Nix shell with PostgreSQL 18.7 installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/jsonpath_encoding.py
python3 tests/type_discovery.py
~~~

The differential suite matched 113 observations including SQLSTATE,
message, detail, cursor position, binary version checks, canonical text
and recovery in both storage layouts.

The unchanged UTF8 jsonpath_encoding regression passed. To reproduce
against a fresh Squeal server, set PORT and run from the repository root.

~~~sh
cache=$PWD/.cache/core-reference
LC_ALL=C PGTZ=UTC TZ=UTC "$cache/build/src/test/regress/pg_regress" \
  --use-existing --inputdir="$cache/postgresql-18.7/src/test/regress" \
  --outputdir="$(mktemp -d)" --bindir="$cache/install/bin" --host=127.0.0.1 \
  --port="$PORT" --user=squeal_regress --dbname=regression --encoding=UTF8 jsonpath_encoding
~~~
