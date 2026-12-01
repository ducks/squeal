# Internal char bytes

Slice 007i2e adds PostgreSQL's internal "char" type, OID 18, width one. SQL casts
and table declarations require the quoted type name. Ordinary SQL CHAR(n)
remains unsupported. Dynamic type lookup accepts the string containing the
quoted name, for example `pg_input_is_valid('a', '"char"')`.

A dedicated byte value represents all 256 values and keeps byte zero distinct
from SQL NULL. Comparisons and ordering are unsigned. Casts to integer interpret
the byte as signed int8; int4-to-char accepts -128 through 127 and rejects other
values. Unsupported direct casts, including bigint and boolean, fail explicitly.

Text input takes the first UTF8 byte, except a backslash followed by exactly
three octal digits, which decodes to a byte. Octal values retain their low eight
bits. Empty input becomes zero. Text output represents zero as an empty string,
ASCII bytes directly and bytes 128..255 as three-digit octal escapes. Binary
input/output is exactly one byte, without character-set conversion.

Text assignment and explicit name casts follow PostgreSQL's rules. Mixed string
comparisons resolve through supported text/name operators. Common-type selection
keeps internal char in its distinct type category, so a mixed text/char IN list
may use separate comparisons while COALESCE rejects incompatible categories.
NULLIF preserves the selected operator's first-argument type. These rules derive
from the pinned char.c, pg_cast.dat and pg_type.dat sources.

## Validation

`tests/char_cases.py` adds 35 exact SQL comparisons and 525 protocol conversations,
including every byte in both output formats, malformed binary widths, zero/NULL,
UTF8 text input, inferred parameters and unsupported casts. Successful wire bodies
and metadata match exactly; errors are compared by phase and SQLSTATE.

The full suite passes 81 Rust tests, six bootstrap tests and 576 exact SQL
comparisons. Unit tests verify every byte's text round-trip and signed conversion,
quoted SQL syntax and malformed stored-value rejection. A restart test preserves
zero, high bytes and NULL while checking unsigned sort order. Existing planner
and collation limitations remain unchanged.
All 21 storage, 18 named-wire, 23 extended-wire, 14 simple-wire and seven
transaction tests pass. Formatting and Clippy pass. The
[Ruby client probe](../evidence/milestones/007i2e-ruby-client.json) still qualifies.
The unchanged boolean file passes at
`evidence/runs/1796141300222075752-1947569-squeal/`. The full schedule was not
rerun for this slice; cumulative whole-file credit remains 2/235.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql'
nix-shell --run 'make test-named-wire && make test-extended-wire && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

Catalog relations and regproc remain incomplete. Internal char provides the
correct representation for catalog flag fields; this slice does not qualify
ActiveRecord initialization or another whole upstream test file.
