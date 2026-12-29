# Timestamp without time zone

Slice 011b5 adds timestamp columns and values with OID 1114, eight-byte signed
microseconds since 2000-01-01, and optional precision from zero to six. Unbounded
metadata has typmod -1; a declared precision is the typmod directly. The captured
Discourse schema contains 817 timestamp columns.

Supported input includes numeric ISO dates and times, BC/AD suffixes, epoch,
and positive/negative infinity. Calendar validation uses the proleptic Gregorian
calendar. Finite input covers PostgreSQL's range, including BC dates. Fractional
input rounds to microseconds. Precision rounding follows PostgreSQL's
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

[Calendar input](TIMESTAMP-INPUT.md) supports named months, relative days,
compact and slash dates, zone-bearing wall clocks and fractional seconds.
Declared precision above six remains unsupported because PostgreSQL's
warning-and-clamp behavior is not implemented.

The [standalone audit](TIMESTAMP-PROFILE.md) covers the upstream timestamp file.
The calendar checks include [binning](TIMESTAMP-BINS.md),
[extraction](TIMESTAMP-FIELDS.md), [formatting](TIMESTAMP-FORMAT.md),
[age and subtraction](TIMESTAMP-AGE.md), and [series](TIMESTAMP-SERIES.md).
See the [compatibility report](COMPATIBILITY-REPORTING.md) for the schedule score.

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
