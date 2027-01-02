# Temporary keys

Temporary tables use the session catalog for primary and unique keys, generated
serial defaults and key changes. Failed inserts still consume serial values.
Explicit currval calls on local sequences and temporary foreign keys remain outside
this slice. Sequence state follows the temporary catalog on transaction rollback.

After cargo build --bin squeal, python3 tests/temp_keys.py matched 10 checks
against PostgreSQL 18.7 including duplicate rejection, the subsequent sequence
gap, and grouping before and after dropping and restoring a key.
