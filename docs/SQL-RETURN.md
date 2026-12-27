# SQL RETURN bodies and function overloads

A scalar RETURN expression uses the binder and execution limits described
in [SQL functions](SQL-FUNCTIONS.md). The language defaults to SQL for
that syntax. Function identities include schema, name and ordered input
types. Replacement preserves the OID of the matching signature. A typed
DROP removes that signature alone.

Calls prefer the most exact input matches. An unknown literal favors
text. If all known argument types agree, the binder also tries that type
for unknowns. Ambiguous cases return 42725. The catalog exposes input
OIDs in proargtypes, an empty prosrc for RETURN bodies, and the declared
leakproof flag. Squeal records that flag as metadata and does not implement
PostgreSQL privilege checks or security-barrier planning.

The bytea signature type supports sha256(bytea) through the existing
sha2 dependency, encode(bytea, 'hex') and two- or three-argument substr.
Text substr counts characters and bytea substr counts bytes. Hex output
is bounded to 32 MiB. Other encode formats are unsupported.

## Verification

```sh
cargo build --bin squeal
python3 tests/sql_return.py
python3 tests/sql_functions.py
python3 tests/type_discovery.py
make lint test test-routines
```

42 RETURN and overload observations and 51 SQL function observations
matched PostgreSQL 18.7. The checks cover typed and inferred arguments,
ambiguous calls, rollback, replacement, selective drop, NULLs and restart.

The [unchanged setup run](COPY-DIRECTORY.md) created both upstream
fipshash definitions. The following check returned
`ba7816bf8f01cfea414140de5dae2223` for both typed calls and NULL for the
last call.

```sql
SELECT fipshash('abc'::text), fipshash('abc'::bytea), fipshash(NULL);
```

The full test_setup script still failed on other statements, including C
functions and operator classes in this branch.
