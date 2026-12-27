# Nested SQL calls

Scalar SQL functions bind calls to function OIDs and declared result
types. Binding a caller never expands its callee's body. Catalog
validation builds the executable expressions from stored SQL, including
after restart. The expressions are shared across catalog snapshots and
rebuilt when function definitions change.

Calls support named and positional arguments, STRICT and CASE branches.
The executor limits one outer SQL function invocation to nine nested
expression levels in its bodies and 4096 calls across all branches.
Exceeding the nesting limit returns SQLSTATE 54001 with the message
`stack depth limit exceeded`. The work limit returns 54000. These local
limits are independent of PostgreSQL's configurable max_stack_depth.
Dropping a function that would leave an unresolved SQL call fails with
2BP01.

The version() result includes Squeal's release, target architecture,
operating system and pointer width. This supports platform checks without
identifying Squeal as PostgreSQL.

## Verification

```sh
cargo build --bin squeal
python3 tests/sql_recursion.py
python3 tests/sql_return.py
python3 tests/sql_functions.py
make lint test test-routines
```

The differential suites matched 26 recursion, 42 SQL RETURN and 51
SQL function observations against PostgreSQL 18.7. Coverage includes
terminating CASE recursion, direct and indirect recursion, strict NULL
handling, failed explicit transactions, rollback and restart.

The unmodified PostgreSQL 18.7 infinite_recurse.sql also needs
[optional regex groups](OPTIONAL-REGEX.md) for the platform guard.
The combined run used b818174, optional-regex fb5b7f9 and this change
with a fresh store and database regression. With REF set to the absolute
reference build root and PORT to the server's loopback port, run

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing infinite_recurse
cmp "$OUT/results/infinite_recurse.out" "$TESTS/expected/infinite_recurse.out"
```

The standalone output matched byte for byte with SHA-256
`4e8267dc7b3adb942b3b3625857b4e16ea490e99c251e935145e6458ba12ce03`.
