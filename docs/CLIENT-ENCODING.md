# Client encoding

Squeal implements UTF-8 wire text. `client_encoding` now exposes that actual
behavior through startup parameters and SQL settings, including SHOW, RESET,
SET LOCAL and prepared execution. Changing the reported alias participates in
the existing transaction settings machinery.

PostgreSQL 18.7 recognizes UTF8 and UNICODE after removing punctuation and folding
ASCII case, provided the original encoding name is shorter than 64 bytes. Squeal
shares this bounded alias check between startup and SQL. Names report UTF8 except
for the exact spelling UNICODE, which PostgreSQL preserves for older JDBC clients.
ParameterStatus reports actual name changes; unchanged assignments add no status.

Other encodings fail with 0A000. There is no Latin-1, SQL_ASCII or other encoding
conversion. Invalid encoding names also return 0A000, unlike PostgreSQL's 22023;
that error distinction remains an explicit gap. Alias qualification uses ASCII
names against the pinned C-locale reference, not arbitrary locale-dependent names.

`tests/client_encoding.py` tests real PostgreSQL and Squeal servers: startup
aliases, setting scope and reporting, prepared execution, Unicode literals and
parameters, malformed query and Bind bytes, Unicode COPY, and failed COPY
atomicity. Data rows are compared independently of engine-specific table OIDs.
Unsupported encodings are recorded separately from differential passes.

Run with `nix-shell --run 'python3 tests/client_encoding.py'`; the test is also
part of `make test-settings-wire`. Unit tests check alias bounds and unchanged
state after rejection. Sources are PostgreSQL's `src/common/encnames.c`,
`src/backend/commands/variable.c` and `src/backend/utils/mb/mbutils.c`.

The unchanged captured Discourse dump passes its UTF8 setting and stops next at
line 16, `pg_catalog.set_config('search_path', '', false)`, with 42883. Accepting
an empty search path will require correct name resolution. Full restore and
actual Discourse boot remain unqualified.
