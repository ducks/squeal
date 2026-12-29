# Named table grants

Slice 260 stores table and view privileges by relation, grantor and recipient.
GRANT and REVOKE accept a list of table privileges, ALL, multiple named roles
and the GROUP spelling. Grants issued WITH GRANT OPTION can be delegated.
Revoking a grant that supports another grant fails in the default RESTRICT
mode. DROP ROLE checks both grantors and recipients.

pg_class.relacl exposes these grants in PostgreSQL privilege order. Explicit
LOCK checks the corresponding operation rights. The permission scope for
SELECT, INSERT and other general DML under SET ROLE remains separately limited.
The supported subset excludes grants back to the owner or grantor, partial
grant authority, explicit CASCADE and revoking individual grant options. The
legacy PUBLIC and CURRENT_USER SELECT paths are unchanged.

## Verification

Use the pinned PostgreSQL 18.7 development shell.

```sh
cargo build --bin squeal
python3 tests/table_grants.py
python3 tests/relation_locks.py
make lint test
```
