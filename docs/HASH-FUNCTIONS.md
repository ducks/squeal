# SQL hash support routines

The seeded lookup3 routine used by partition routing also serves the SQL
support functions. A zero seed skips the seed mix, and ordinary results use
the low 32 bits. Floating-point zero and NaN, numeric weight and scale, and
IPv4 and IPv6 widths follow their PostgreSQL type-specific rules.

The current aggregate value support covers int4 arrays, int4 ranges,
bounded canonical int4 multirange literals, JSONB, and composite records
with int4 and text fields. ACL subscripting reads actual relation grants
and resolves role IDs. Multiranges are expression inputs only. General
multirange storage and arbitrary type-specific operator classes are outside
this slice.

The VALUES path accepts rows, two-argument int4range constructors and
mixed numeric and integer literals. Timestamp input validates numeric zone
suffixes and preserves the wall clock for timestamp without time zone.

Run python3 tests/hash_functions.py for paired checks of raw results and
error codes. Run python3 tests/hash_partitions.py to verify routing.
