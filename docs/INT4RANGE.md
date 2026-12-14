# Integer ranges

Slice 011b36 implements int4range using PostgreSQL 18.7's range grammar,
canonicalization, ordering and wire representation. Values are typed finite
integer bounds, unbounded endpoints or an empty range, not unchecked strings.

## Values and execution

Finite bounds normalize to inclusive lower and exclusive upper bounds. For
example, `(1,5]` becomes `[2,6)` and `(1,2)` becomes `empty`. Original reversed
bounds fail with 22000. Equal bounds become empty unless both are inclusive.
Canonicalization uses checked increments: an inclusive upper bound of 2147483647
or exclusive lower bound of 2147483647 can overflow with 22003. An omitted bound
is infinite, distinct from a bound at an int4 extremum.

Text input handles quoted/escaped bounds, ASCII whitespace and the integer input
syntax already supported by the engine. The explicit input limit is 64 KiB.
Ordering compares empty ranges first, then lower and upper bounds, with infinities
ordered appropriately. Generic comparisons, IN, CASE, COALESCE, NULLIF,
GREATEST/LEAST, DISTINCT and ORDER BY use these canonical values.

Text and binary parameters/results use OID 3904. Binary input validates flags,
lengths and bounds, then canonicalizes. As PostgreSQL does, it masks reserved flag
bits and permits extra bytes inside a length-delimited int4 bound after its first
four bytes; trailing bytes outside the range are rejected. Short or malformed
frames fail explicitly. No peer-controlled binary length drives an allocation.

## Catalog and input functions

pg_type includes int4range with range_in (OID 3834), type kind `r`, and a pg_range
row mapping 3904 to subtype 23. range_in(cstring,oid,integer) supports the concrete
range OID 3904 and returns transient anyrange metadata (OID 3831). Other range OIDs
fail explicitly. anyrange_in rejects nonnull input; anyrange cannot be stored in
columns. Polymorphic comparisons are outside the supported subset.

anyrange has text output but no binary input/output function. Binary parameter
input fails even for NULL. Binary result output fails when rows are emitted,
including a NULL row, while LIMIT 0 needs no output function. The protocol sends
an SQL error and remains usable rather than dropping the connection.

## Storage and scope

INSERT, typed defaults, ALTER DEFAULT and text COPY retain canonical ranges.
Both WAL layouts and checkpoint thresholds 1/1000 preserve values/defaults through
process crashes and discard uncommitted rows. Recovery rejects malformed or
noncanonical persisted strings and pseudo-type columns. Failed COPY batches
publish no rows.

Range constructors/accessors, containment/overlap/set operators, range CHECK
expressions, other range types, multiranges and range arrays remain unsupported.
Differential qualification includes 42 SQL statements, 1,241 exact protocol
conversations and 50 exact range/input error comparisons. An additional NOT NULL
check compares SQLSTATE and primary message only: Squeal still omits PostgreSQL's
failing-row DETAIL. That existing diagnostic gap receives no parity credit.

The original summary_sections table is empty in the retained fixture; its
unchanged CREATE and empty COPY are qualified separately from synthetic populated
range tests. Full catalog capacity, separate DDL/data import and Discourse boot
remain unqualified. The upstream whole-file score stays 2/235, not rerun here.

See [milestone evidence](../evidence/milestones/011b36-int4range-values.json) for
commands and final counts. Raw local artifacts are in
`evidence/runs/20261214-int4range`.
