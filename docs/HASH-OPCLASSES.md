# Hash operator classes

Squeal registers nondefault hash operator classes for int4 and text.
Each declaration creates its own operator family. A class accepts the
built-in equality operator in strategy 1 and a registered SQL function
in support slot 2. The function takes the class input and an int8 seed
and returns int8. Its identity is resolved using the schema, name and
argument types.

The following query lists the extended hash functions for registered
classes.

~~~sql
SELECT c.opcname, c.opcintype, a.amproc
FROM pg_opclass c JOIN pg_amproc a ON c.opcfamily = a.amprocfamily
WHERE a.amprocnum = 2
ORDER BY c.opcname;
~~~

The pg_opclass, pg_opfamily, pg_amop and pg_amproc relations expose the
user registrations. Strategy 1 references PostgreSQL equality operator
OID 96 for int4 or 98 for text. The optional extended hash procedure
belongs to the operator family. Dropping its SQL function removes that
member from every affected family while keeping their equality operators.
Rolling back the drop restores the registrations.

Class, family and member identities use the durable OID allocator.
Recovery checks namespace and function references, exact signatures,
duplicate identities and the 128-class limit. Catalog snapshots retain
the selected metadata across subsequent DDL.

This slice omits built-in class inventories, default classes, standard
hash support slot 1, shared families, partition routing, index execution
with custom classes and DROP OPERATOR CLASS.

## Verification

Run in the Nix shell with the pinned PostgreSQL 18.7 source and installation.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/hash_opclasses.py
python3 tests/sql_functions.py
python3 tests/pg_class.py
~~~

The focused test reads both function and class declarations from
test_setup.sql. It compares class and member joins, operator and function
numbers, metadata, SQLSTATEs and rollback behavior against PostgreSQL.
It also checks the extended protocol and verifies unchanged local OIDs
after checkpoint and WAL recovery.
