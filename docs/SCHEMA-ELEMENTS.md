# Schema elements

CREATE SCHEMA with AUTHORIZATION accepts a single plain table of up to 64
boolean, smallint, integer, bigint or text columns. Schema creation checks
qualified targets against the new namespace before installing any objects.
Other element kinds are rejected. Schema tables are available through
qualified reads, pg_class and pg_attribute. Writes outside public and
general search path resolution are outside this slice.

DROP SCHEMA CASCADE handles the table created with the schema. It refuses to
cascade into stored routines. Other types of schema dependencies and general
cascade processing remain unsupported.

Run `cargo build && python3 tests/schema_elements.py` inside nix-shell to
compare ownership, qualification, rollback, schema cascade and metadata.

On the combined branch all 14 observations and the 17 role checks matched.
The unmodified create_schema regression passed in a fresh database,
including table descriptions under SET ROLE and all three cascade notices.
