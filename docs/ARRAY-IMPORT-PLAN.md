# Array and schema import dependencies

This is a reference audit, not an implemented array slice or Squeal compatibility
pass. It uses the retained 401-table snapshot, including its plugin schema. A
fresh core-only snapshot must be separately captured before changing that baseline.

## Measured schema

The restored 3,716-column manifest contains 40 array columns:

| Element type | Columns |
| --- | ---: |
| varchar | 17 |
| int4 | 13 |
| int8 | 8 |
| inet | 1 |
| text | 1 |

Twenty-six array columns have typed empty-array defaults: seven int8, ten int4,
eight varchar and one text. The inet array is `api_keys.allowed_ips`.
These counts measure column declarations, not non-NULL values or application
query requirements. The reference report retains the complete column list.

There are **1,073 column defaults**, including 366 nextval expressions and 707
other defaults. The previous 366 count was only pg_dump's separate DEFAULT object
annotations; inline defaults were omitted. Fourteen defaults use CURRENT_TIMESTAMP
and one uses gen_random_uuid(). The manifest also has 2,606 NOT NULL columns,
zero identity columns and zero generated columns. None of this establishes
support for constraints, defaults or sequence execution in Squeal.

## Array implementation boundary

1. Introduce typed array values with dimensions, lower bounds and flattened
   row-major elements. PostgreSQL supports up to six dimensions. Empty arrays
   have zero dimensions, not an invented one-dimensional zero-length shape.
   Preserve NULL array, empty array, NULL element, string `NULL` and empty string
   as different values. Checked products and aggregate memory accounting must
   precede allocations; malformed dimensions cannot bypass wire/snapshot limits.
2. Implement text codecs with element-specific delimiters and escaping. Nested
   dimensions must be rectangular. Quoted NULL is text; unquoted NULL is a NULL
   element under the default array_nulls setting. Nondefault lower bounds round
   trip. Keep unsupported array_nulls settings explicit until implemented.
3. Extend SQL type syntax and casts with element typmods. PostgreSQL truncates
   each element for an explicit varchar(2)[] cast, but rejects oversized elements
   assigned to that column. Array type syntax must not erase that distinction.
4. Add generated catalog identities backed by real codecs, including element
   OIDs and actual input routines. Current Type is Copy and catalogs enumerate
   scalar input routines, so element-type descriptors and array input's extra
   arguments need deliberate representation changes. Dimensions belong to array
   values; multidimensional arrays do not require recursively nested array types.
   Do not register nonexistent routines
   just to satisfy adapter discovery.
5. Implement wire arrays using dimensions, flags, element OID, length/lower-bound
   pairs and length-delimited element values. A length of -1 denotes NULL.
   Validate lengths, shape products, element OIDs and payload exhaustion before
   allocating. Binary output is not JSON or the textual array spelling.
6. Qualify COPY's two decoding layers, crash recovery and actual adapter decoding.
   Only advertise equality/order when element operators and dimension tie-breaks
   are implemented. Identical elements with different lower bounds are unequal;
   NULL array elements compare equal to each other and sort above non-NULL
   elements. Textual or derived Vec ordering is insufficient.

Start with existing scalar element types and add inet arrays after the inet
branch integrates. JSONB and arrays should remain separate: PostgreSQL json has
no equality operator, so a generic array implementation cannot invent json[]
equality. Subscripting, slicing, ANY/ALL, containment and array manipulation
functions are separate operator/expression work, not implied by storage support.

## Defaults and sequence order

Implement constant defaults and NOT NULL first, with real stored schema metadata,
DEFAULT expressions and omitted-column handling. Explicit NULL does not use a
default. Prepare must not execute volatile defaults, and execution must evaluate
them at the appropriate row/transaction boundary. CURRENT_TIMESTAMP needs a
transaction timestamp; a guessed import-time literal would change semantics.

Sequences need separate state and persistence design. Reference probes show
nextval increments and setval changes survive transaction rollback. The boolean
argument to setval matters: setval(seq,42,false) makes the next nextval return 42,
then 43. Schema creation/drop and sequence value mutation cannot share a single
rollback policy. Define locking, crash behavior, ownership, regclass resolution,
session currval/lastval and failure bounds before implementing default nextval.
Do not relax the existing table durability promises to accommodate sequences.

## Reproduction

```sh
nix-shell --run 'python3 scripts/discourse_capture/import_dependencies.py \
  --manifest /home/ducks/dev/squeal/evidence/runs/20261203-discourse-restore/manifest.json \
  --output /tmp/squeal-import-dependencies-20261206.json'
```

The tool starts an isolated pinned PostgreSQL server, runs 15 reference probes,
and records exact stdout/stderr/exit status plus the manifest hash. It refuses
to overwrite output. The source input and raw report are local artifacts;
[audit evidence](../evidence/milestones/011b14-array-import-audit.json) retains
their hashes and measured results. Three expected error probes exercise ragged
arrays (22P02), assignment typmods (22001) and NOT NULL (23502).

No Squeal engine code changes or upstream pass credit belong to this audit.
The later [typed-array implementation](ARRAYS.md) follows this plan; its separate
qualification report records engine progress without changing this reference evidence.
