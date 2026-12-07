# JSONB values

Slice 011b15 implements JSONB (OID 3802) with exact decimal numbers, decoded
Unicode strings, arrays and canonical objects. Duplicate decoded keys keep the
last value. Object keys sort by UTF-8 byte length, then bytes. Numeric equality
ignores display scale while output retains it: `1.2300e2` becomes `123.00`,
which compares equal to `123`. Numbers never pass through floating point.

Comparison follows PostgreSQL's scalar and container ordering, including the
root empty-array exception. SQL NULL remains distinct from JSON null. Existing
comparisons, IN, NULLIF, CASE, COALESCE, DISTINCT and ORDER BY use typed values.
JSONB supports casts to/from JSON and strings, typed assignments, text COPY and
the executable jsonb_in catalog routine. Binary JSONB is a version byte of 1
followed by canonical UTF-8 JSON. Actual ActiveRecord OID::Jsonb decoding and
prepared binds are covered by the adapter probe.

Storage serializes canonical JSON text, reparses it on recovery and rejects
noncanonical or invalid stored values. This avoids serde's recursive wrapper
depth limit and allows canonical numeric output to exceed the input size bound.
Both WAL and checkpoint recovery exercise 128-level documents and numeric
expansion beyond 1 MiB. Valid-checksum corruption tests exercise syntax, duplicate
keys, key ordering, whitespace and forbidden Unicode zero.

## Bounds and gaps

User input is bounded to 1 MiB, nesting to 128 containers, and conservative
memory/output accounting to 32 MiB. PostgreSQL numeric limits apply: up to
131072 digits before the decimal point and 16383 fractional digits. Own capacity
limits return 0A000 or 54001 and propagate through input-validation functions.
Canonical stored text has a separate 32 MiB input allowance for numeric expansion.

Extraction, containment, SQL/JSON functions, JSONB arrays and scalar numeric or
boolean casts remain unsupported. Scalar casts return 0A000 even for SQL NULL.
String comparison is qualified for the reference's C collation only. Invalid
wire input tests compare SQLSTATE separately; full PostgreSQL JSON error CONTEXT
and error-phase parity remain unqualified.

## Validation

```sh
nix-shell --run 'make lint test'
nix-shell --run 'cargo build --bin squeal && python3 tests/sql_differential.py --jsonb-only'
nix-shell --run 'make test-sql'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

Results and artifact hashes are in
[the milestone report](../evidence/milestones/011b15-jsonb.json).
This slice does not qualify full Discourse import, replay or boot. The whole-file
upstream score remains 2/235; that schedule was not rerun for this type slice.
