# Random UUIDs and defaults

Slice 011b35 adds PostgreSQL 18.7's zero-argument gen_random_uuid() and uuidv4().
Each execution obtains 16 bytes from the operating system through getrandom,
then sets the RFC version-4 and variant bits. Entropy failures return XX000,
`could not generate random values`. No clock, counter, seeded generator or cached
UUID substitutes for entropy.

## Evaluation

The binder retains a volatile expression. Parse, Bind and Describe do not run it.
CREATE/ALTER store a typed executable default source, not one generated UUID.
INSERT and omitted-column COPY evaluate that source for each row; zero-row COPY
needs no entropy. Casts around defaults retain their runtime coercion steps.
New Bind/Execute cycles generate fresh values; re-executing a completed SELECT
portal returns no further rows. Portal suspension remains unsupported. Rollback discards inserted rows, not calls to entropy.
Mixed sequence/UUID defaults retain existing nontransactional sequence semantics.

Expressions used by DISTINCT or sorting must execute before those operations.
Volatile output expressions unused by an independent sort execute after sorting,
up to the requested offset plus limit. OFFSET-discarded rows still evaluate their
projections; LIMIT 0 does not. Unsorted execution keeps row-by-row filter/output
ordering. Retained source rows for deferred projections count toward the existing
query memory budget. CASE and COALESCE preserve short-circuit evaluation.

## Storage and qualification

Both WAL layouts preserve generated values and executable defaults across process
crashes. Recovery validates the source type, null placeholder, missing sequence
identity and cast steps without generating a new value. Fault injection tests
entropy failure, atomic failed INSERT/COPY, failed transaction recovery, preparation
without entropy, projection timing and resuming normal generation after restart.

Differential tests compare deterministic output and protocol metadata/control
frames exactly. Random values are checked independently for type, canonical form,
version/variant bits, freshness and within-conversation coherence. Their bytes
are not expected to match PostgreSQL. The focused suite checks 49 deterministic
conversations and 18 random-result conversations, with 426 distinct generated
values per engine, plus eight deterministic SQL statements and two bad signatures.

The original dsa_statement_of_records CREATE now passes, improving independent
original declaration acceptance from 394 to 395 of 401. It has no retained rows.
Remaining declarations require five qualified extension types and int4range.
Full catalog capacity, separate DDL/data import and actual Discourse boot remain
unqualified. The upstream whole-file score stays 2/235, not rerun in this slice.
Other UUID generation versions, extraction and arrays are outside this slice.

See [milestone evidence](../evidence/milestones/011b35-random-uuid-defaults.json)
for commands, counts and artifact hashes. Raw local evidence lives in
`evidence/runs/20261214-random-uuid`. Runtime entropy qualification covers Linux;
this slice does not claim testing on other platforms supported by getrandom.
