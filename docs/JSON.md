# JSON values

Slice 011b13 implements PostgreSQL json (OID 114) as validated, original text.
Whitespace, duplicate object keys, key order, number spellings and Unicode escape
spellings survive input, output and storage unchanged. SQL NULL remains distinct
from the JSON value `null`.

The validator checks object/array structure, strings, escapes, literals and
number syntax without converting numbers to floating point or decoding strings.
This matters for PostgreSQL json: huge exponents, escaped zero and lone UTF-16
surrogate escapes are accepted when merely storing JSON text. JSONB has different
conversion rules and is not implemented by this slice.

Catalog discovery advertises the executable json_in function. Explicit string
casts, existing COALESCE/CASE expressions, typed rows, text and binary parameters
and results, text COPY, WAL and checkpoint recovery use real JSON values. Binary
json is UTF-8 JSON text, without the version byte used by jsonb. The unchanged
ActiveRecord adapter handles decoded documents and prepared JSON binds.

PostgreSQL json has no equality or ordering operators. Comparisons, IN, NULLIF,
DISTINCT, ORDER BY and GREATEST/LEAST reject JSON instead of treating it as
lexically comparable text. Extraction operators, SQL/JSON functions, aggregates,
and arrays of JSON remain separate work. [JSONB](JSONB.md) and JSON/JSONB
conversions are implemented by slice 011b15.

## Bounds and diagnostics

The validator accepts at most 128 nested containers, returning 54001 beyond
that limit. Parameter values retain the existing 1 MiB bound. Payload and portal
snapshot accounting charge the complete retained text. Input-validation functions
propagate the resource-limit error instead of claiming the JSON syntax is invalid.

Invalid grammar returns 22P02 with PostgreSQL's primary message and token or
grammar detail. Full JSON error CONTEXT and error-phase parity are not qualified:
the current SQL error representation does not carry PostgreSQL's JSON line
context. Differential input-error-info rows exercise the returned diagnostic
fields; malformed wire inputs and missing operators are checked separately for
SQLSTATE and do not count as exact diagnostic matches.

## Validation

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-storage test-extended-wire test-named-wire test-settings-wire test-transactions'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

Results and retained hashes are recorded in
[the milestone report](../evidence/milestones/011b13-json.json).
This type slice does not qualify the full Discourse import or boot. The unchanged
upstream regression score remains 2/235; that schedule is not rerun here.
