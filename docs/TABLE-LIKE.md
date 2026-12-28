# CREATE TABLE LIKE

Each LIKE expands in declaration order before merging INHERITS parents.
The result has its own relation identity and rows. Names, types, type
modifiers and NOT NULL declarations are copied. The source can be dropped
without removing the copy. Temporary tables can copy other temporary
tables in the same session.

INCLUDING and EXCLUDING apply left to right within each LIKE.

* DEFAULTS retains bound sequence references and creates fresh default
  identities. A copied serial default shares the original sequence.
* CONSTRAINTS copies named CHECK expressions in the supported immutable
  subset. Use unqualified column names so they bind to the destination.
  ALTER TABLE ADD CONSTRAINT CHECK validates existing rows before publication.
* INDEXES supports ordinary primary keys. A deferred primary key or any
  secondary index causes a feature error.
* COMMENTS copies column comments by name after the column order is final.
* ALL selects the supported metadata above.

Explicit IDENTITY, GENERATED, STORAGE, STATISTICS and COMPRESSION options,
views and mixed permanent and temporary catalogs are unsupported. The usual
128 column and 32 CHECK limits apply.

## Evidence with PostgreSQL 18.7

~~~sh
make lint test
cargo build --bin squeal
python3 tests/table_like.py
python3 tests/inheritance.py
python3 tests/check_storage.py
~~~

The focused suite matched 62 observations in both storage layouts and
rechecked seven reads after restart. It also checked unsupported options
and reuse of a target name after a failed CREATE. The inheritance suite
matched 46 observations and repeated 20 after restart. Both CHECK storage
tests passed.

The unchanged create_table_like regression still fails. The opening cases
through DROP TABLE inhg matched. The first difference is the table using
GENERATED ALWAYS AS IDENTITY. Later cases also require psql description
queries and secondary index copying. Reproduce with a fresh regression
database on PORT.

~~~sh
cache=$PWD/.cache/core-reference
regress=$cache/build/src/test/regress
input=$cache/postgresql-18.7/src/test/regress
LC_ALL=C TZ=UTC "$regress/pg_regress" --bindir="$cache/install/bin" \
  --inputdir="$input" --expecteddir="$input" --outputdir="$(mktemp -d)" \
  --dlpath="$regress" --host=127.0.0.1 --port="$PORT" --user=squeal_regress \
  --dbname=regression --encoding=UTF8 --use-existing create_table_like
~~~
