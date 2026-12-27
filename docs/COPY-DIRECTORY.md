# Server-side text and CSV COPY

By default file COPY returns SQLSTATE 42501 for a valid destination.
The server option `--copy-from-dir /absolute/directory` grants **every
session** read access to direct regular files in that directory. Use a
dedicated, trusted, read-only directory containing only shareable data.
Keep database files, credentials, hard links and untrusted writers out.
Squeal opens the directory and files read-only. It does not require
read-only mount permissions.

Use a canonical, absolute, non-root directory. The server pins an open
directory descriptor at startup. Each path component is opened without
following symlinks. SQL paths must use the exact prefix and a single
filename. Relative paths, dot components, nested paths, symlinks,
directories and FIFOs are rejected. Renaming the configured directory
does not redirect the open descriptor to a replacement.

```sql
CREATE TABLE items (id int, label text);
COPY items (id, label) FROM '/srv/import/items.tsv';
```

This supports simple-query text and CSV COPY with the same UTF-8 decoder,
defaults, constraints and transaction handling as COPY FROM STDIN.
Limits are 8 MiB and 10000 rows per input. Binary, custom options,
PROGRAM, and server-side writes are unsupported. File errors abort the
statement and put an explicit transaction in the failed state.

## Verification

```sh
cargo build --bin squeal
python3 tests/copy_directory.py
make lint test
```

The file suite matched 31 PostgreSQL 18.7 observations, including result
rows, command tags, transaction status and error codes. It also checked
the directory boundary, both limits and persisted readback after restart.
The STDIN suite matched 19 successful conversations and checked 12 error
cases and transaction boundaries. Exact diagnostic text is outside this
comparison.

To reproduce the upstream data check, use an absolute canonical reference
build root as REF. Start Squeal with a fresh store and set PORT to the
loopback port. In a second shell run the pg_regress command.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
target/debug/squeal --listen "127.0.0.1:$PORT" --database regression \
  --data-dir "$(mktemp -d)/store" --copy-from-dir "$TESTS/data"

OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing test_setup
for table in onek tenk1 person road
do
  "$REF/install/bin/psql" -X -At -h 127.0.0.1 -p "$PORT" -U squeal_regress \
    -d regression -c "SELECT count(*) FROM $table"
done
```

Unchanged test_setup.sql loaded 1000 rows into onek, 10000 into tenk1,
50 into person and 5124 into road. The overall script failed. In this
branch the inherited tables emp, student and stud_emp could not be created
and other setup statements were unsupported.

## CSV input

Use WITH (FORMAT csv) or WITH CSV for the default comma delimiter and
double quote. An empty unquoted field is NULL. A quoted empty field is
empty text. Double a quote to include it inside a quoted field. Newlines
inside quoted fields remain part of the text. A malformed later record
aborts the entire statement. The same decoder handles files and STDIN.

Run python3 tests/copy_csv.py to compare single-byte protocol frames,
file input, stored values and errors against PostgreSQL.
