# SQL query export

~~~sql
COPY (SELECT 'あ', NULL, '', 'a,b') TO '/data/out.csv' WITH (FORMAT csv, ENCODING 'UTF8');
~~~

The SQL layer returns the parsed path, text or CSV bytes and a command result
with the number of rows. Path authorization, writing the file and
publishing the result belong to the caller. This API never opens a file.

Queries use the session's SELECT executor and respect transaction
visibility. Values use the session text format. In CSV a NULL produces an empty
field and an empty string produces two quotes. CSV fields containing a
comma, quote, carriage return or newline are quoted, with each internal
quote doubled by default. A lone backslash followed by a period is quoted in a
single-column row for compatibility with older readers.

Output uses client_encoding unless explicitly overridden. Supported
encodings are UTF8, LATIN1 and EUC_JP. The server writes to its
[opt-in scratch directory](COPY-SCRATCH.md) using text or CSV and LF.
The fully escaped data must fit within 8 MiB. Without HEADER, an empty
result produces zero bytes and a COPY 0 tag.

Run the SQL tests in the Nix shell.

~~~sh
cargo test --bin squeal copy_export
~~~
