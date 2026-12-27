# Timestamp without time zone

Slice 011b5 adds timestamp columns and values with OID 1114, eight-byte signed
microseconds since 2000-01-01, and optional precision from zero to six. Unbounded
metadata has typmod -1; a declared precision is the typmod directly. The captured
Discourse schema contains 817 timestamp columns.

Supported input includes numeric ISO dates and times, BC/AD suffixes, epoch,
and positive/negative infinity. Calendar validation uses the proleptic Gregorian
calendar. Finite input covers PostgreSQL's range, including BC dates. Fractional
input currently accepts up to six digits. Precision rounding follows PostgreSQL's
signed epoch-relative behavior, including values before 2000 and day rollover.

PostgreSQL can round its last finite timestamp to the exclusive input endpoint.
Squeal preserves that computed value in storage and output, while rejecting it
on text or binary input, matching the distinction in PostgreSQL.

Explicit session context carries DateStyle through expression evaluation and
wire output. ISO, MDY and Postgres, MDY affect both returned timestamps and
casts to strings. TimeZone does not shift a timestamp without time zone.
The same context applies to prepared statements and transaction-local settings.

The executable input routine `timestamp_in(cstring, oid, int4)`, OID 1312,
accepts raw precision as its third argument. Type catalog discovery, inferred
parameters, binary values, comparisons, ordering, NULL expressions, and stored
column typmods use the actual timestamp type.

## Scope

The ISO clock accepts a whitespace-separated UTC suffix, ignoring case.
It preserves the wall clock for timestamp without time zone. Named months,
relative dates, compact dates, slash dates, other time zone suffixes and
submicrosecond inputs remain
unsupported. Valid forms outside the implemented grammar fail explicitly with
0A000. Declared precision above six is also unsupported because PostgreSQL's
warning-and-clamp behavior is not implemented. Timestamp with time zone, date,
interval, datetime arithmetic and current-time expressions are separate work.

Unsupported-form guards are recorded separately from exact PostgreSQL parity.
The upstream whole-file score remains 2/235; this does not qualify the Discourse
import or boot gate.

## Validation

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-wire test-extended-wire test-named-wire test-transactions test-settings-wire test-storage'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

Differential tests compare SQL output and diagnostics, exact protocol metadata,
binary values and error phases. Storage tests cover process-crash recovery,
precision preservation, infinities, NULL, the computed upper endpoint and
checksum-valid corruption of stored values and precision declarations.
