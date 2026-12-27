# Fixed-width SQL characters

Columns and casts with unquoted `char` or `character` default to width
one. The bare typed literal `char 'abc'` retains all three characters.
Widths from 1 to 10485760 count characters. The result uses bpchar
OID 1042 and a type modifier of width plus four. Quoted `"char"` and
`pg_catalog.char` still use the internal byte type, OID 18.

Short input receives ASCII space padding. Assignment discards excess
spaces and rejects other excess input with SQLSTATE 22001. An explicit
cast truncates to the requested width. Comparison between bpchar values
ignores trailing ASCII spaces. Casts to text drop those spaces. Table
storage and plain text wire output retain the padding.

## Verification

Run `cargo build --bin squeal && python3 tests/sql_character.py` in the
project shell. The comparison checks row metadata, values, errors and
prepared statements, then restarts Squeal before reading the table again.

All 32 observations matched PostgreSQL 18.7. The 34 scalar-array
observations matched across both storage layouts. The unchanged
`test_setup.sql` under pg_regress created and filled CHAR_TBL on a fresh
store. VACUUM and unrelated setup statements still failed. Running
`char.sql` requires temporary table shadowing in addition to this work.
The comparison covers scalar characters and text-format protocol values.
