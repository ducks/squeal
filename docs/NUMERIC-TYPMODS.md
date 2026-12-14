# Numeric precision and scale

Slice 011b34 adds numeric(p,s) and numeric(p), including signed scale. Precision
is 1 through 1000; scale is independently -1000 through 1000. An omitted scale
means zero. Scale greater than precision is valid. Invalid declarations return
22023 with PostgreSQL's diagnostic.

The existing exact decimal representation rounds ties away from zero, then checks
precision. It never converts through floating point. Negative scale rounds to
powers of ten left of the decimal; positive scale fixes displayed fractional
digits. The rounded absolute value must be below 10^(precision-scale), with zero
always fitting. Overflow returns 22003, `numeric field overflow`, with the
precision/scale DETAIL.

Examples: 9.994 as numeric(3,2) becomes 9.99, while 9.995 overflows after rounding
to 10.00. 99499 as numeric(2,-3) becomes 99000, while 99500 overflows. Scale greater
than precision restricts the leading fractional zeros: numeric(3,5) can retain
0.00999, but not 0.01000.

## Execution and metadata

Columns, casts, COPY and defaults apply the same coercion. Defaults retain their
source value and cast steps, so CREATE can accept a default that overflows only
when INSERT evaluates it. Failed INSERT batches/COPY publish no rows. Prepared
schemas include precision and scale, while inferred parameter OIDs remain 1700.

Wire type modifiers use ((precision << 16) | (scale & 0x7ff)) + 4. Unconstrained
numeric remains -1. Binary results retain exact scale. Unary signs drop the
modifier; matching COALESCE/GREATEST/CASE arguments preserve it; NULLIF retains
its left argument's modifier. Comparison does not round one operand to the
other's precision. numeric_in applies supported packed modifiers, with values
below 4 treated as unconstrained.

Parameter-dependent overflow can occur at Bind in PostgreSQL and Execute in
Squeal. Tests record that timing difference separately while comparing SQLSTATE,
primary message and DETAIL. PostgreSQL constant folding can also change portal
metadata for mixed-modifier constant COALESCE; this slice does not claim parity
for that existing planner gap.

## Storage and bounds

The legacy serialized unit type `Numeric` is unchanged. Modified types use a
separate NumericModified representation. Catalog validation rejects invalid
precision/scale and rows whose values or displayed scales violate their column
type. Stored default source types and cast steps are checked too; valid unrounded
source literals remain valid defaults. Cached row proofs and prepared schema
identity include the complete type.

Both WAL layouts at checkpoint thresholds 1/1000 preserve modified and legacy
unconstrained numerics, typed default changes and committed rows through process
crashes. Uncommitted rows disappear. Valid-checksum corruption tests cover invalid
column/default/cast-step modifiers and values violating precision, positive scale,
negative scale or scale greater than precision.

Existing finite numeric bounds remain: 4096-byte input and expanded output. No
NaN/infinities, binary input, numeric arrays, arithmetic or float8-to-numeric cast
is added. Raw packed modifiers outside the supported declaration domain explicitly
return 0A000 rather than emulating PostgreSQL's unchecked internal combinations.

## Retained schema and evidence

All six original numeric-modifier declarations now pass, including numeric(20,10)
and numeric(10,4) columns with 0.0/1.0 defaults. They have zero retained rows.
Independent CREATE acceptance improves from 388 to 394 of 401. Remaining gates
are five qualified extension types, int4range and gen_random_uuid(). Full catalog
capacity, separate DDL/data and application replay still require qualification.
No full restore or Discourse boot is claimed; upstream whole-file score stays
2/235, not rerun for this slice.

Behavior follows pinned PostgreSQL 18.7 numeric.c and parse_coerce.c. See
[milestone evidence](../evidence/milestones/011b34-numeric-typmods.json) for commands,
counts and hashes. Raw local evidence is in
`evidence/runs/20261214-numeric-typmods`.
