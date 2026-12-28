# Role password storage

PostgreSQL 18.7 password.sql passes unchanged under pg_regress with
`--use-existing password` against a fresh database. Repeat with
`make lint test`, `cargo build --bin squeal`, `python3 tests/role_passwords.py`,
`python3 tests/query_regex.py` and `python3 tests/role_attributes.py`.

The paired password test compares 36 observations on each WAL layout.
It independently checks the generated SCRAM fields for synthetic inputs,
random salts, verifier imports, masked pg_roles output, legacy MD5 warnings,
rename, rollback and restart. The default is SCRAM-SHA-256 at 4096 iterations.
Imported verifiers are limited to 512 bytes and SCRAM work to 100000 iterations.
Legacy MD5 is available for compatibility and clears on role rename.

Loopback trust authentication remains unchanged. The bootstrap user can
read pg_authid. Keep the endpoint, query logs and storage private. This
feature does not enable password authentication or secure an exposed server.

For catalog reporting, regexp_replace accepts numbered references, whole
match and escaped backslashes on a single greedy ASCII branch without the
global flag. Existing expression and output limits apply.
