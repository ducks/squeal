# Simple Query batches

One frontend Query message may contain several SQL statements. The SQL
lexer recognizes separators outside comments and quoted content. Empty
segments are ignored. An entirely empty message gets EmptyQueryResponse.
Positions in errors count characters from the beginning of the message.

The parser checks for syntax errors before execution. Each command resolves
names against the current transaction, so it sees preceding DDL and SET.
A command error ends the message immediately. Previously sent rows and
command tags remain visible to the client even if the implicit transaction
rolls back. Explicit transaction exits divide a message into separate groups.
COPY completion follows those same boundaries. Extended Parse retains its
single-statement restriction.

Run `python3 tests/simple_batch.py` after building the server and the
PostgreSQL 18.7 reference. The test compares command tags, rows, COPY frames,
warning and error SQLSTATEs, positions, readiness and psql output.
The existing SQL grammar and lexer token limit still apply to the message.
