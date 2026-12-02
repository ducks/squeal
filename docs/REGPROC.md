# Procedure identifiers

Slice 007i2g adds regproc (OID 24, width 4) as an unsigned 32-bit procedure
identity. SQL literals, columns, parameters, text/binary results, casts,
comparisons, ordering, DISTINCT, joins and durable storage support the type.
Zero is a valid value, displayed as `-`, distinct from NULL.

Names resolve through the [executable function inventory](FUNCTIONS.md):
booleq, boolne, pg_input_is_valid, pg_input_error_info and the
[type input routines](TYPE-INPUT.md) added in slice 007i2h.
Numeric OIDs remain representable even without a registered
function. Such values display numerically; registered identities display names.
PostgreSQL has many more functions, so output for an OID outside Squeal's actual
inventory can intentionally differ from PostgreSQL.

## Input and conversions

- Exact `-` means zero. Nonempty all-digit strings use oid input rules, including
  octal spellings such as `060` (OID 48). Signed, padded and hexadecimal strings
  instead enter function-name lookup.
- Unqualified and pg_catalog-qualified names support whitespace, quoted
  identifiers, doubled quotes and ASCII case folding of unquoted identifiers.
  Identifiers truncate silently at a UTF8-safe 63-byte boundary. Parsing still
  validates the full input after truncation.
- Database-qualified names are explicitly unsupported (0A000). Arbitrary schemas,
  user-defined procedures, overloaded functions and mutable search paths are not
  implemented. Missing names fail with 42883; malformed names with 42602.
- Int4 casts reinterpret signed bits; int8 casts require the unsigned OID range.
  Regproc-to-int4 reinterprets bits, while regproc-to-int8 preserves unsigned value.
  OID conversions preserve identity. Text/name conversions use the input/output
  rules. Boolean and internal char casts fail, including typed NULL values.
- Integer/OID assignment to regproc is supported; text/name assignment requires
  an explicit cast. Text and name destinations use procedure display spelling.
- Binary parameters/results use four unsigned network-order bytes. Text input
  requires UTF8 without zero bytes. Wrong binary widths fail at Bind.

## Expression typing

Regproc comparisons use OID operators. Consequently `$1 = 'booleq'::regproc`
infers OID 26, and NULLIF with regproc arguments returns OID, even when both
arguments start as regproc. COALESCE and GREATEST/LEAST instead retain the first
type for regproc/OID mixtures; regproc wins over integer inputs. CASE uses the
existing ELSE-first common-type rules.

IN keeps array element typing separate from comparison typing. Multiple
non-column values first convert to their common type, then to the operator type.
For example, regproc IN ('booleq', 'boolne') accepts those names, but the one-item
form regproc IN ('booleq') tries OID input and fails. `$1 IN ('booleq'::regproc, $2)`
infers parameter OIDs `[26, 24]`. These are PostgreSQL behaviors, not special
handling of adapter queries.

## Persistence and remaining scope

Stored procedures use their own unsigned value representation. Invalid numeric
ranges fail deserialization, and an integer substituted into a regproc column
fails catalog validation. Restart tests preserve registered, unknown, zero and
NULL identities and their casts.

Slice 007i2h supplies actual input-function identities; 007i2i exposes them through
[pg_type](TYPE-CATALOGS.md) and qualifies unchanged ActiveRecord initialization.
Follow-up 007i3 qualifies [adapter transactions and table reads](ADAPTER-OPERATIONS.md).
The Discourse read-only milestone remains open. No full upstream schedule was
rerun; the verified score is 2/235.

Generic diagnostic limitations remain: unsupported explicit casts and invalid
literal INSERT assignments can omit PostgreSQL's caret position. Protocol tests
check cast SQLSTATE and error phase without claiming identical diagnostic fields.

## Validation

```sh
nix-shell --run 'make test lint test-sql test-named-wire test-extended-wire test-wire test-transactions test-storage test-upstream'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

Behavioral references are PostgreSQL 18.7 regproc.c, varlena.c
(SplitIdentifierString), parse_expr.c (transformAExprIn), parse_oper.c
(make_scalar_array_op), pg_type.dat, pg_cast.dat and pg_proc.dat.

All 88 Rust tests and six specification tests pass. The differential suite matches
647 SQL statements exactly (71 new), plus 70 regproc protocol conversations, two
regproc scripts and all existing protocol/script comparisons. Named-wire (18),
extended-wire (23), simple wire (14), transactions (7) and storage (22) pass.
The real Ruby pg client qualifies unchanged; its report is
`evidence/milestones/007i2g-ruby-client.json`.
The unchanged upstream boolean test passes in
`evidence/runs/1796161168898185426-2711746-squeal/report.json`.
