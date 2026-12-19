# PostgreSQL real values

Squeal implements real/float4 as a distinct binary32 value, with PostgreSQL type
OID 700, four-byte wire encoding and the executable float4in input identity.
This supplies the result type required by pg_trgm. Extension installation and
trigram SQL dispatch remain separate work.

Values store IEEE bits, preserving signed zero and NaN payloads through binary
parameters, results and durable storage. SQL ordering makes all NaNs equal and
greater than infinity, and makes signed zeros equal. WAL comparisons and default
identity checks instead compare bits so those representations are not lost.

Text input uses a private C locale and strtof_l, avoiding double rounding through
float8. Overflow and underflow-to-zero fail with 22003; finite subnormals remain
valid. Explicit float8 narrowing applies the same overflow/underflow checks.
Integer conversion rounds ties to even before checking the destination range.

Text rendering implements PostgreSQL's midpoint-excluding shortest-decimal
rules and real-specific scientific notation boundary. The Ryu float conversion
is adapted from ryu 1.0.23 under the existing Boost license in
src/server/sql/float8/LICENSE-BOOST, sharing its tables and common arithmetic.
For nonpositive extra_float_digits, rendering uses max(1, 6 + setting)
significant digits. Settings affect execution and output as with existing float8.

Columns, literal defaults, CHECK comparisons, text COPY, casts, prepared values,
ordering, IN, NULLIF and common-type expressions use the new type. Mixed numeric
operator resolution is distinct from common-type selection: integer/real
comparisons widen to float8, while a real common-type expression can round to
real. NULLIF retains the first resolved operand's type, including cross-width
float comparison. SQL arrays of real, float precision syntax, float-to-numeric
conversion, general floating arithmetic and wider PostgreSQL operator/function
coverage remain gaps.

## Qualification commands

```sh
nix-shell --run 'make test-float4'
nix-shell --run 'make lint test test-storage'
```

The focused probe compares real SQL and protocol sessions, including mixed-type
metadata, malformed parameters, COPY atomicity and rounding boundaries. Errors
compare SQLSTATE and primary message; other simple-query frames compare exactly.
Protocol probes compare SQLSTATE/error phases and exact successful frames.
Formatter sampling checks every exponent with boundary mantissas, seeded random
bit patterns and every supported legacy precision setting.

Storage tests kill real processes in append/preallocated layouts and both
checkpoint/WAL modes. Binary results verify signed-zero and NaN payload bits.
Valid-checksum mutation tests reject a real value stored under a float8 column.
The engine retains the existing parameter-to-text constant-folding timing gap
relative to PostgreSQL when settings change between Bind and Execute. No whole
upstream regression-file pass is claimed by these focused checks.
