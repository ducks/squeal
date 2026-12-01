# OID scalar type

Slice 007i2c adds PostgreSQL's oid type, with type OID 26, length four and an
unsigned 32-bit value range. It is distinct from int4 despite sharing a wire
width. Values use the existing integer value representation, with unsigned
validation at parameter, stored-catalog and binary-output boundaries.

Supported operations include table columns and inserts, text/binary parameters
and results, explicit casts, equality/order comparisons, joins, IN, common-type
expressions and parameter inference. NULL results preserve OID metadata.

## Input and coercion

The reference sources are PostgreSQL 18.7 oid.c, numutils.c:uint32in_subr,
int8.c:i8tooid/oidtoi8, and pg_cast.dat. Text parsing matches the pinned Linux
reference's decimal, octal, hexadecimal and binary spellings, ASCII whitespace,
signed input compatibility and overflow/error ordering. Output is unsigned
decimal. Binary values are exactly four bytes in network byte order.

Int4 casts reinterpret the 32-bit value: -1::int::oid is 4294967295, and casting
that OID back to int4 yields -1. Int8-to-OID casts instead enforce 0..4294967295;
negative bigint input fails 22003. OID-to-int8 preserves the unsigned value.
Integral operands coerce to OID in comparisons and common-type expressions.
OID-to-integer assignment casts work, while boolean/OID casts are rejected even
for NULL inputs. OID is not treated as an int8 LIMIT/OFFSET expression.

Persisted OID values are validated as unsigned integers during recovery. This
adds a type to the existing storage representation; older binaries reject the
unknown type rather than reading it as a signed integer.

## Validation

`tests/oid_cases.py` adds 64 exact SQL comparisons, 26 protocol conversations and
two persistent scripts. The protocol cases compare metadata, inferred types,
text and binary values, NULLs, and error phases/SQLSTATEs. Error text is compared
by the SQL suite; the protocol suite compares error codes rather than backend
source-location fields. The existing constant-folding phase limitation remains
documented separately in IN-EXPRESSIONS.md.

The full suites pass 78 Rust tests, six bootstrap tests and 510 exact SQL
comparisons. A new process-restart test checks high OIDs and subsequent casts;
unit tests reject negative or oversized stored/parameter OIDs. The real Ruby
client still qualifies in the [committed report](../evidence/milestones/007i2c-ruby-client.json),
originating at `evidence/runs/1796089580064799359-4157341-ruby-client/report.json`.
All 19 storage tests, 18 named-wire tests, 23 extended-wire tests, 14 simple-wire
tests and seven transaction tests pass. The unchanged boolean regression passes
at `evidence/runs/1796089602854903602-4158972-squeal/`. The full schedule was not
rerun for this slice; cumulative whole-file credit remains 2/235.

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql'
nix-shell --run 'make test-named-wire && make test-extended-wire && make test-wire && make test-transactions && make test-storage && make test-upstream'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

## Catalog dependency

OID is a prerequisite for correctly typed pg_type/pg_range identifiers. Catalog
relations are not implemented by this slice. The discovery columns also require
PostgreSQL name, internal "char" and regproc behavior; those must not silently
be exposed as ordinary text/integer columns. Oidvector, OID arrays, identifier
aliases, arithmetic operators and the full upstream oid test remain unsupported.
No additional whole-file compatibility pass is claimed.
