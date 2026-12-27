# PostgreSQL escape strings

The E-string scanner accepts one or two hexadecimal digits after \x and up
to three octal digits after a backslash. Both produce bytes, so a single
UTF-8 character can span several escapes. With no hexadecimal digit, \x
produces the literal x. Invalid UTF-8 and NUL bytes fail with SQLSTATE 22021.

Unicode escapes take exactly four digits after \u or eight after \U. A
high UTF-16 surrogate requires a following escaped low surrogate. The scanner
reports malformed escapes with SQLSTATE 22025 and PostgreSQL's hint. Invalid
values and invalid pairs report 42601 at the offending token.

The original copyencoding.sql expression SELECT E'\u3042' produces あ.
File COPY and client encoding conversion are outside this scanner change.

## Verification

After building squeal, run `python3 tests/escape_strings.py` and
`python3 tests/unicode_sql.py` in the Nix shell. PostgreSQL 18.7 matched
all 42 escape string observations and 34 existing Unicode observations.
The differential checks compare result bytes and error code, message,
position and hint, including extended protocol parsing.
