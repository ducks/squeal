# Inherited tables

~~~sql
CREATE TABLE person (name text, age int);
CREATE TABLE employee (salary int) INHERITS (person);
CREATE TABLE student (gpa float8) INHERITS (person);
CREATE TABLE assistant () INHERITS (employee, student);

SELECT name FROM person;
SELECT name FROM ONLY person;
~~~

The first query includes rows in all four tables. An assistant appears
once even though two paths reach it. The second query reads rows
stored directly in person. INSERT and COPY write to the named table.

The column list starts with parent columns in declaration order. A
repeated name must have the same type and modifier. Matching columns
merge in place and preserve NOT NULL requirements. Local columns follow.
A parent scan projects its columns by name, including when an earlier
parent shifted their positions in a child.

Direct parent names are part of the stored table metadata. Recovery
validates parent existence, uniqueness, creation order, inherited column
order, type and nullability. pg_inherits exposes the child and parent
OIDs, one-based sequence and a false detach flag. A parent cannot be
dropped while children depend on it.

Each table accepts up to eight permanent parents. Scans retain the
10,000-row and 32 MiB limits. Inherited defaults, CHECK constraints,
temporary inheritance and recursive UPDATE or DELETE are unsupported.
Parent updates and deletes fail before changing any rows. Altering
defaults and constraints on parents is also restricted.

## Verification

~~~sh
make lint test
cargo build --bin squeal
python3 tests/inheritance.py
~~~

The focused suite loads the person, emp, student and stud_emp statements
and COPY data from PostgreSQL 18.7 test_setup. It compares command
tags, column metadata, merge notices, SQLSTATEs and row payloads with
PostgreSQL. All 46 checks matched. A restart repeated 20 comparisons,
including a view, prepared statements, a join, ONLY and pg_inherits.
The test also exercises native mutation guards. A separate unit test
rejects missing, duplicate and cyclic parents and reordered columns
during catalog validation.
