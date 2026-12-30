# Procedure column privileges

The initial standalone run after adding procedure fields failed init_privs.
The explicit mapping rejected any new column, even when granting SELECT
on the entire relation. Procedure attribute numbers now come from the
pinned pg_attribute descriptors by name. Unknown fields still fail.

Run `cargo build --bin squeal && python3 tests/init_privs.py && make lint`
in the Nix shell. All 40 privilege observations matched PostgreSQL 18.7.
The test grants SELECT on all seven added fields and compares column ACLs
after grants, rollback and restart. Other relation and privilege kinds
remain subject to the existing restrictions.
