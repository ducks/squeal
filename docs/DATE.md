# Dates

Slice 011b11 implements date (OID 1082) as signed days from 2000-01-01,
with independent infinity sentinels. Its finite range is 4714-11-24 BC through
5874897-12-31, wider than timestamp. Calendar conversion reuses the licensed
PostgreSQL translation already used by timestamp.

Date input accepts numeric and compact dates, named months, Julian days,
ordinal dates, BC/AD, epoch, infinities and ISO timestamps with a local clock.
ISO display accepts MDY, DMY and YMD input orders. Postgres display requires
MDY. SQL and German displays and the full PostgreSQL date lexer remain
unsupported. The transaction timestamp and session zone determine CURRENT_DATE
and the relative words now, yesterday, today and tomorrow. A cast without a
transaction clock rejects relative input. Error-info rows preserve error details
and hints.

In the Nix shell, `cargo build --bin squeal && python3 tests/date_input_order.py`
matched 161 observations on PostgreSQL 18.7 including the input matrix,
calendar-day differences, isfinite, range errors and local setting rollback.

String casts, date/timestamp casts and assignments, comparison, ordering and
existing conditional expressions operate on typed values. Timestamp-to-date
conversion floors negative timestamps to the correct day. Date-to-timestamp
conversion checks timestamp's narrower range. NULL and infinities survive both
directions. Subtracting finite dates yields an integer day count. More general
calendar arithmetic and date/time coercions remain incomplete.

Catalog discovery exposes the executable date_in routine. Text and four-byte
binary parameters/results, atomic text COPY and durable WAL/checkpoint recovery
preserve date values. Actual ActiveRecord discovery, decoding and prepared binds
use the new type through the existing PostgreSQL adapter.

## Validation

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-storage test-extended-wire test-named-wire test-settings-wire test-transactions'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

Qualification passes 1,220 exact SQL comparisons, including 45 new date cases;
146 exact date protocol conversations; three invalid binary-date Bind SQLSTATE
checks; and two persistent date scripts covering DateStyle rollback and COPY.
The binary error checks do not claim full diagnostic parity. Unit tests cover
unsupported grammar explicitly. Existing checks pass: 116 Rust, 15 Python,
33 storage, 23 extended-wire, 18 named-wire, 18 settings and seven transaction
tests. Recovery covers the full date range, infinities and NULL through both
WAL and checkpoints.

See the [initial date evidence](../evidence/milestones/011b11-date.json).
The [full schedule](../evidence/milestones/389-upstream-progress.json)
now includes date.sql among the qualified passes. Application imports
and startup remain separate checks.
