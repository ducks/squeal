# Dates

Slice 011b11 implements date (OID 1082) as signed days from 2000-01-01,
with independent infinity sentinels. Its finite range is 4714-11-24 BC through
5874897-12-31, wider than timestamp. Calendar conversion reuses the licensed
PostgreSQL translation already used by timestamp.

Input supports numeric ISO dates with at least four year digits, BC/AD, epoch
and infinities. Output follows the supported ISO/MDY or Postgres/MDY DateStyle.
Relative dates, slash dates, month names and timestamps as date input remain
explicitly unsupported. Input validation functions propagate that unsupported
status rather than report a valid PostgreSQL spelling as invalid. Error-info
rows now preserve input errors' detail and hint fields.

String casts, date/timestamp casts and assignments, comparison, ordering and
existing conditional expressions operate on typed values. Timestamp-to-date
conversion floors negative timestamps to the correct day. Date-to-timestamp
conversion checks timestamp's narrower range. NULL and infinities survive both
directions. Mixed date/timestamp comparisons and common-type selection, date
arithmetic, time zones and broader input grammar remain future work.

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

See [recorded evidence](../evidence/milestones/011b11-date.json). The whole
upstream suite was not rerun; its score remains 2/235. This implements the type
used by 28 captured Discourse columns, not a qualified full import or boot.
