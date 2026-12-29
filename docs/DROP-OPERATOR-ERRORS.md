# DROP OPERATOR diagnostics

Slice 384 distinguishes an incomplete signature from an unknown operand
type or absent operator. PostgreSQL parses the two argument slots before
reporting type lookup failures. A single type followed by a closing
parenthesis raises 42601 at that parenthesis with a hint to use NONE.
The parser retains unresolved type and schema errors until it checks
the signature. Array rank and typmod do not define distinct overloads.

Complete signatures use the existing operator lookup and deletion paths.
The tests confirm that a failed DROP leaves the operator callable and that
a successful DROP removes it. An explicitly qualified missing operator
includes the schema in its diagnostic.

## Evidence

The debug build used a shared Cargo target with `target/debug` linked
to the shared debug directory. A standalone checkout can use its default
target. The PostgreSQL 18.7 reference and source are under
`.cache/reference`.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && CARGO_TARGET_DIR=/tmp/squeal-369/target cargo build --bin squeal && python3 tests/drop_operator_errors.py && python3 tests/create_operator.py && python3 tests/operator_ddl.py && python3 tests/operator_links.py && python3 tests/domain_equality.py'
```

The focused test reads all 13 DROP OPERATOR statements unchanged from
errors.sql. It compares SQLSTATE, message, position, hint and detail for
errors and wire frames for successful commands.

Squeal matched 48 signature checks, including every pinned DROP OPERATOR
case. The existing suites matched 41 creation and privilege checks,
34 operator DDL checks, 14 link observations and 20 domain equality checks.

## Limits

The supported catalog remains limited to public user operators, bigint
comparisons and domain equality. This slice does not add DROP IF EXISTS,
multiple drops, CASCADE, built-in operator removal or full schema search.
The comparisons do not qualify the complete errors.sql file.
