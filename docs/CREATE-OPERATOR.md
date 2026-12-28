# Prefix operators and object permissions

Slice 251 extends operator DDL to include prefix calls. Builtin implementations
have fixed signatures and PostgreSQL function OIDs. The supported set includes
integer equality, inequality and addition, path intersection and factorial.
Operator links preserve the identity of pre-existing shells. Operator owners
are recorded in pg_operator and checked during ALTER and DROP.

Object rights use role OIDs. CREATE OPERATOR checks schema CREATE, USAGE on
enum arguments and result types, and EXECUTE on the implementation. Direct
grants and PUBLIC permissions are independent. Dropping a referenced role
requires releasing its rights and ownership. Function and enum removal clears
their grants. This covers operator creation in public. General object access
control and grants with grant option remain outside this slice.

The expression parser supports BETWEEN for literals and columns. Anonymous
blocks accept boolean locals, RAISE INFO and EXECUTE of one literal scalar
SELECT INTO a local variable. Dynamic writes are unsupported. The factorial
argument limit is 1000. Path intersection permits up to a million candidate
segment pairs. Comments on defined operators and additional namespaces remain
unsupported.

## Verification

Run inside the pinned Nix environment with PostgreSQL 18.7 installed.

```sh
cargo build --bin squeal
python3 tests/create_operator.py
python3 tests/operator_ddl.py
make lint test
```

The paired suite compares 41 observations across creation, permission denial,
successful grant, use, restart and cleanup. The upstream test needs the public
schema grants from test_setup. With a fresh regression database, the regression
module and the reference data directory enabled, run the pinned pg_regress
with its matching psql under the C locale and UTC.

```sh
pg_regress --use-existing --dbname=regression --host=127.0.0.1 --port="$PORT" --user=squeal_regress --encoding=UTF8 --bindir="$BINDIR" --inputdir="$REGRESS" --expecteddir="$REGRESS" --outputdir="$OUT" --dlpath="$MODULE_DIR" test_setup create_operator
```

Both unchanged scripts matched their expected files.

The comparison checks SQLSTATE on failures and column metadata on success.
For revoked EXECUTE, invocation currently reports 42501 after RowDescription.
PostgreSQL reports the same error before sending RowDescription. Role-based
EXECUTE and operator permissions here do not establish general multi-user
security or support connection authentication.
