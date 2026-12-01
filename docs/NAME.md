# Catalog name scalar

Slice 007i2d adds PostgreSQL's name type: OID 19, declared width 64, and a maximum
value length of 63 bytes. Case and whitespace are preserved. Text input and casts
truncate long values at a UTF8 character boundary. Binary input instead rejects
values of 64 bytes or more with 42622. Binary output contains the name bytes
without padding or a terminator. NULLs retain name metadata.

The implementation follows pinned PostgreSQL 18.7 name.c, varlena.c:text_name,
pg_cast.dat and parse_coerce.c. Comparisons use the existing C-locale ordering;
arbitrary collations remain unsupported.

Name and text implicitly convert in both directions. Common-type expressions
therefore retain the first selected known string type, with CASE retaining its
existing ELSE-first selection. This can truncate a later text operand. Mixed
name/text comparisons preserve the full text operand. NULLIF retains its first
operand's type, while IN preserves the distinction between common-type groups
and individual comparisons. Parameter inference and prepared metadata follow
these same rules.

Supported scalar-to-name casts use PostgreSQL output spellings, including t/f
for booleans. Name-to-text preserves the value; explicit casts to the supported
numeric and boolean types use their existing parsers. Stored and directly bound
name values must be valid, zero-free UTF8 strings shorter than 64 bytes. Recovery
rejects oversized or zero-containing values instead of silently truncating them.

## Evidence

`tests/name_cases.py` adds 31 exact SQL comparisons, 21 protocol conversations
and a result-header script. Tests cover empty/NULL values, ASCII and multibyte
boundaries, case, mixed string comparisons, common types, IN, joins, assignments,
binary input errors and inferred types. Protocol error checks compare SQLSTATE
and phase; metadata and successful wire bodies are compared exactly.

The full suite passes 79 Rust tests, six bootstrap tests and 541 exact SQL
comparisons. The new restart test preserves multibyte truncation and NULLs.
Catalog validation tests independently reject malformed stored names.
All 20 storage, 18 named-wire, 23 extended-wire, 14 simple-wire and seven
transaction tests pass, along with formatting and Clippy. The
[Ruby client probe](../evidence/milestones/007i2d-ruby-client.json) still qualifies.
The unchanged boolean file passes at
`evidence/runs/1796135522789815883-1720763-squeal/`. The full upstream schedule
was not rerun for this slice; cumulative verified credit remains 2/235.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql'
nix-shell --run 'make test-named-wire && make test-extended-wire && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

This is a scalar-type prerequisite for pg_type.typname. Catalog relations,
internal "char" and regproc remain incomplete. No new whole-file upstream
compatibility pass or ActiveRecord initialization qualification is claimed.
