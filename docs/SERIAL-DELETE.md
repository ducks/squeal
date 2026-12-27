# Serial keys and DELETE target aliases

Permanent CREATE TABLE accepts smallserial, serial and bigserial, including
serial2, serial4 and serial8. Each creates an integer column with NOT NULL,
a typed owned sequence and an early-bound nextval default. Generated sequence
names account for collisions in the public schema. Unnamed inline PRIMARY KEY
uses the existing primary key and index machinery. All objects publish together
after validation. Dropping the table drops the owned sequence and key.

DELETE accepts a target alias with or without AS. Its WHERE and RETURNING
expressions see the alias. A reference to the hidden target name reports the
alias hint and position. DELETE USING and temporary serial columns remain
unsupported. The sequence default INSERT path also accepts repeat with
supported arguments free of sequence effects, checking immutable arguments
before allocating values.

## Validation

PostgreSQL 18.7 pg_regress with --use-existing against a clean Squeal
regression database passed the unchanged delete test. The output matched
expected/delete.out byte for byte with SHA256
`265580eba81e5be94b903b5402ed5467711c84147829dd093e176350d4f750b2`.
The test exercises deletion of a 10,000-character value through Squeal's
existing storage. It does not verify PostgreSQL's physical TOAST layout.

After building the server, run `python3 tests/serial_delete.py` and
`python3 tests/delete_rows.py` in the Nix shell. Both append and preallocated
WAL passed 53 serial and alias comparisons plus 62 DELETE comparisons per
layout. Coverage includes sequence exhaustion and rollback, duplicate keys,
generated name collisions, prepared aliases, restart recovery and cleanup.
