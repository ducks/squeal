# JSON extraction and Unicode diagnostics

The JSON and JSONB operators `->` and `->>` accept text keys and integer
indexes. Negative indexes count from the end. A missing value produces SQL
NULL. JSON null survives `->` and becomes SQL NULL with `->>`.

JSON extraction preserves the original span of the selected value, including
string escapes, numeric spelling and internal whitespace. Keys use decoded
text, so the last occurrence wins even when the same name uses different
escapes. Extraction validates Unicode escapes across the document, including
unselected fields. JSONB decodes strings during input and returns canonical
values. JSONB root scalars support indexes 0 and -1.

Unicode failures include the PostgreSQL detail and a bounded JSON line
excerpt in the wire context field. The text overload of `octet_length`
counts UTF-8 bytes in server text. Other overloads remain outside this change.

## Verification

PostgreSQL 18.7 pg_regress with --use-existing passed the unchanged UTF8
json_encoding test. Squeal output matched expected/json_encoding.out with
SHA256 `37702c339767f879e76ef63abf52152de18e610591d1cd693049f69e24365458`.

After building the server, run `python3 tests/json_encoding.py` in the Nix
shell. All 55 comparisons matched PostgreSQL, covering metadata, exact field
values, binary results, SQLSTATE, message, detail, position and context.
Existing JSON and JSONB differential suites and jsonb_field_text.py passed.
