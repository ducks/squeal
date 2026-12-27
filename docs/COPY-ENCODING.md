# COPY input encoding

COPY FROM STDIN and COPY FROM a permitted file accept FORMAT text or csv
and an optional ENCODING string. Options in parentheses can appear in
either order. The old WITH CSV ENCODING syntax is also accepted.

The server validates the conversion before entering COPY mode, buffers at
most 8 MiB of input and converts to UTF8 before interpreting text escapes,
CSV delimiters or quoted fields. This accepts multibyte sequences split
across frames. The converter supports UTF8, LATIN1, EUC_JP and EUC_KR and
their existing aliases. Other encodings return 0A000. The default in this
slice is UTF8.

On conversion failure, the ErrorResponse W field identifies the table and
logical record number. A quoted CSV newline stays within its record.
This scope covers source encoding errors. It does not provide every COPY
column or constraint diagnostic. No rows are published from a failed COPY.

Run the commands in spec 068 in the development shell. The differential
test compares 35 observations with PostgreSQL 18.7, including the command
tags, rows, transaction status, SQLSTATE, error message and COPY context
for file and single-byte STDIN inputs. It checks refusal of an unsupported
encoding separately. The full copyencoding regression also needs COPY TO,
client encoding settings and the regression runner's file directory.
