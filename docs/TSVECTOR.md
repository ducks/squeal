# Typed tsvector values

Slice 011b32 implements stored PostgreSQL tsvector values with type OID 3614 and
executable input function tsvectorin, OID 3610. These are normalized lexemes with
positions and weights. Tokenization, dictionaries, tsquery, matching, ranking and
search indexes remain unimplemented. Storing a search vector does not qualify
Discourse search or application boot.

## Semantics

Input accepts quoted/unquoted lexemes, escaped characters, doubled quotes,
positions and A/B/C/D weights. Lexemes sort by byte order and duplicates merge.
Positions sort numerically; duplicate positions keep the stronger weight, subject
to PostgreSQL's boundary rule: normalization stops on the 256th distinct position
or a newly retained position 16,383. Later duplicates at that boundary are not
processed. Input positions up to signed-int maximum clamp to 16,383.

Output uses quoted lexemes and canonical position/weight notation. Empty vectors
and NULL remain distinct. Equality, ordering, DISTINCT, IN, COALESCE, NULLIF and
GREATEST/LEAST use typed values. Ordering follows PostgreSQL's packed datum size,
lexeme count, position presence, lexeme bytes and descending position/weight
comparisons, rather than comparing rendered text.

Text/name/varchar casts, typed defaults, INSERT, text COPY, text parameters and
binary results are supported. The binary result includes the lexeme count and
null-terminated lexemes, each followed by position count and packed weights and
positions. Direct input functions and pg_input_is_valid/error_info execute real
input validation. Binary parameters, tsvector arrays, typmods and CHECK expressions
using tsvector are explicitly unsupported in this slice.

## Bounds and durability

Input and canonical output are each limited to 64 KiB, with at most 4,096 distinct
lexemes. PostgreSQL's 2,047-byte lexeme bound applies. Positions greater than
2,147,483,647 are explicitly rejected instead of relying on C integer overflow.
Squeal's own resource limits return 54001 and propagate through input validation;
PostgreSQL lexeme-length errors return 54000. Existing catalog and wire budgets
also apply. These are logical bounds, not a total RSS guarantee.

Serde stores canonical text inside a typed TsVector value. Recovery rejects
noncanonical, malformed or oversized payloads, including stored defaults, before
serving clients. Both WAL formats and checkpoint thresholds 1/1000 retain vector
rows/defaults through process crashes and discard uncommitted rows. Valid-checksum
corruption tests cover invalid positions, ordering, quoting, sizes and structures.

## Retained Discourse data

The original declarations and COPY blocks for post_search_data (16 rows),
topic_search_data (12) and user_search_data (3) import unchanged. Every field
matches PostgreSQL before and after restart. Six independent CREATE declarations
are newly accepted: those three plus category_search_data, chat_message_search_data
and tag_search_data. The independent schema audit improves from 379 to 385/401.

The remaining declarations need numeric modifiers (6), qualified extension types
(5), UUID (4) and int4range (1). Their lack of retained rows does not permit
omitting their schema. The 128-relation bound, separate DDL, remaining data and
real application replay are still full-import gates. No full restore or Discourse
boot is claimed. Whole upstream test credit remains 2/235, not rerun here.

## Evidence

The source reference is pinned PostgreSQL 18.7 tsvector.c, tsvector_parser.c and
tsvector_op.c, with type/function identities from pg_type.dat and pg_proc.dat.
Generic differential tests include randomized normalization/comparison, Unicode,
escapes, saturation/truncation boundaries, casts, metadata, text/binary results,
failed Bind recovery and COPY atomicity. Syntax errors compare SQLSTATE and
primary messages; direct-column origin metadata remains an existing gap.

See [milestone evidence](../evidence/milestones/011b32-tsvector-values.json) for
exact commands, counts and hashes. Local raw evidence is in
`evidence/runs/20261213-tsvector`.
