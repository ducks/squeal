# Exact finite numeric values and decimal defaults

Squeal parses decimal and exponent literals as exact numeric values (OID 1700),
not floating-point literals. Numeric preserves significant decimal digits and
display scale independently. Equality and ordering ignore insignificant trailing
zeros; output, stored defaults and WAL changes preserve their scale.

The decimal representation is shared with the existing JSONB implementation.
It uses decimal digits, a decimal-point position and display scale. No dependency
or host floating-point conversion is involved in numeric storage or comparison.

Supported operations include unconstrained numeric/decimal columns, literals,
unary signs, comparison, ORDER BY, DISTINCT, common-type conditional expressions,
text parameters/results, binary results, text COPY, CREATE/ALTER defaults and
integer/text/float8 casts. numeric_in(cstring, oid, -1) is executable and backs
the numeric entry in the bounded pg_type inventory.

Conversion to integer rounds ties away from zero, including exact int8 boundary
checks. Conversion to float8 follows PostgreSQL numeric_float8: render the exact
numeric, then run float8 input conversion. For example, 9007199254740993.0 remains
distinct from 9007199254740992.0 until an explicit or assignment float conversion.
An overflowing float default can be defined, but consuming it fails atomically.

Stored numeric strings are parsed and validated during deserialization. Catalog
validation independently checks the value/type pairing. Recovery tests cover both
WAL layouts and checkpoint thresholds 1/1000, precise row values, changes to
default scale, post-recovery inserts and corrupt default payloads with valid
record checksums.

## Discourse audit

Independent unchanged CREATE TABLE probes improve from 365 to 373 of 401. Newly
accepted declarations are posts, post_action_types, reviewable_scores, reviewables,
top_topics, topic_hot_scores, ask_ai_logs and llm_models.

The original topics declaration progresses beyond its decimal defaults and now
fails at its named CHECK constraints: has_category_id and pm_has_no_category.
The initial slice acceptance expected the whole declaration to succeed; this
newly exposed constraint requirement is recorded as a separate gate. No constraint
was removed to claim a successful import.

This audit tests each declaration independently, dropping accepted tables between
probes. It does not exercise the 128-table limit, separate defaults/sequences,
indexes, subsequent constraints, extensions, COPY data or application traffic.
The retained capture includes optional plugins. Full import and Discourse boot
remain unqualified; unchanged whole upstream coverage remains 2/235.

## Boundaries

Numeric input and expanded decimal output are each bounded to 4,096 bytes. Larger
values fail explicitly; PostgreSQL supports a wider range. Precision/scale
modifiers are now qualified in [slice 011b34](NUMERIC-TYPMODS.md). Special values
(NaN/infinities), binary input parameters, numeric arrays,
arithmetic and float8-to-numeric conversion remain unsupported. Decimal input
accepts ordinary decimal/exponent syntax, not digit separators or radix prefixes.
Bare integer literals outside int8 remain outside the existing integer parser's
supported range. None of these limits is a PostgreSQL parity claim.

Protocol comparisons use expression projections where necessary to avoid the
existing unsupported table/attribute-origin metadata. They do not normalize that
metadata or claim that direct-column provenance is implemented. Prepared inserts
are followed by SELECT; INSERT RETURNING remains unsupported.

Qualification passes 214 Rust and 22 Python tests, 1,794 exact SQL statements,
65 exact numeric protocol conversations, ten error SQLSTATE checks, 98 storage
tests and all wire, transaction and unchanged ActiveRecord suites.

See [milestone evidence](../evidence/milestones/011b29-decimal-defaults.json) for
commands, counts, hashes and retained artifacts.
