# Role administration

Slice 252 stores connection limits, comments, direct memberships and database
CREATE grants in the database-local privilege registry. Membership edges use
stable role OIDs. ADMIN, INHERIT and SET are independent options. New roles
created by a role administrator grant ADMIN back to that creator. The
createrole_self_grant setting controls the optional SET and INHERIT bits.
Membership grants reject cycles. Role attribute changes require CREATEROLE
with appropriate ADMIN rights and the matching capabilities. The implementation
checks SET ROLE against the session identity. RESET ROLE restores that identity.

Scope is limited to the current database. There is one grantor per database
CREATE grant. General cross-database roles, authentication, connection limit
enforcement, positive grants of predefined roles and dynamic database creation
remain unsupported. Connection limits are stored catalog values.

## Validation

With PostgreSQL 18.7 installed and the pinned Nix environment active, run

```sh
cargo build --bin squeal
python3 tests/role_membership.py
python3 tests/role_attributes.py
make lint test
```

The differential test uses two connections separated by a Squeal process
restart. It checks permission denials, membership changes, delegated database
grants and role comments across rename and rollback. The upstream create_role
script also requires table, view and schema ownership changes.

The paired suite matched 51 observations in role_membership.py and 24 in
role_attributes.py. The unchanged upstream probe passed test_setup. The
first remaining create_role difference was the tenant CREATE TABLE under
a switched session identity.
