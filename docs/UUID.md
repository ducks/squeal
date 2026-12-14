# Typed UUID values

Slice 011b33 adds UUID as a fixed 128-bit value, with PostgreSQL type OID 2950,
16-byte wire metadata and executable uuid_in input function OID 2952.

Input accepts 32 hexadecimal digits, optional braces and optional single hyphens
after groups of four hexadecimal digits. Uppercase input normalizes to lowercase
8-4-4-4-12 output. Whitespace, missing digits, misplaced separators and trailing
characters are rejected. All bit patterns are valid UUID values; input does not
restrict version or variant bits. Ordering compares the 16 bytes unsigned.

Typed defaults, INSERT, COPY, equality/order, DISTINCT, IN, COALESCE, NULLIF and
GREATEST/LEAST use UUID values. Text/name/varchar casts and text/binary Bind values
and results preserve their types. Binary input requires exactly 16 bytes. Short
input returns 08P01; excess bytes return 22P03 identifying the offending parameter.
Failed Bind and COPY recover through the normal protocol/transaction paths.

Stored UUIDs serialize as canonical strings inside typed values. Deserialization
rejects malformed and noncanonical payloads before serving clients. Both WAL
layouts and checkpoint thresholds 1/1000 preserve rows and typed defaults through
process crashes while discarding uncommitted rows. Corruption tests rewrite valid
checksums to exercise malformed stored rows and defaults, not only checksum errors.

Version/timestamp extraction, UUID arrays/typmods and UUID CHECK expressions
remain unsupported. Follow-up [011b35](RANDOM-UUID.md) adds secure version-4
generation and execution-time defaults. The evidence below records the original
011b33 scope.

## Retained schema

The original email_logs, external_upload_stubs and post_reply_keys declarations
are newly accepted. The fourth UUID declaration, dsa_statement_of_records, now
reaches its unsupported gen_random_uuid() default. All four tables are empty in
the retained fixture; this slice qualifies their declarations, not captured UUID
row data. Independent CREATE acceptance is 388/401, previously 385/401.

Remaining declaration gates are numeric modifiers (6), qualified extension types
(5), int4range (1) and UUID generation (1). Empty tables still require correct
schema semantics. Full catalog capacity, separate DDL/data and application replay
remain unqualified. The upstream whole-file score remains 2/235, not rerun here.

## Evidence

Behavior follows pinned PostgreSQL 18.7 uuid.c and pg_type.dat/pg_proc.dat.
Differential checks cover all 128 optional separator masks, arbitrary binary UUIDs,
normalization, comparison, casts, metadata, syntax errors, binary lengths, COPY
atomicity and prepared reuse. PostgreSQL-versus-PostgreSQL harness checks carry
no Squeal compatibility credit.

See [milestone evidence](../evidence/milestones/011b33-uuid-values.json) for exact
commands, counts, artifact hashes and limits. Raw evidence is retained locally
under `evidence/runs/20261213-uuid`.
