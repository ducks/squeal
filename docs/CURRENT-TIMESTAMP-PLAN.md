# Current timestamp defaults: prerequisite gates

The retained Discourse dump has 14 CURRENT_TIMESTAMP defaults across 13 tables.
They include core user_stats, group_users, user_api_keys and
user_associated_accounts columns. Accepting the syntax without its type and
execution semantics would freeze or misinterpret values.

PostgreSQL 18.7 source and live reference observations establish three stages:

The transaction clock gate is complete (011b26). The bounded timestamptz gate is
implemented in 011b27; see [supported ranges and qualification](TIMESTAMPTZ.md).
Clock SQL expressions and defaults are complete in 011b28; see
[supported behavior and qualification](CURRENT-TIMESTAMP.md).

1. **Transaction clock.** Capture wall-clock microseconds after a complete
   frontend command message and before catalog lock waits. Copy the message time
   when a transaction starts, retain it through that transaction, and clear it at
   termination. Supply it explicitly to execution rather than reading the clock
   per row or during default creation.
2. **Timestamp with time zone.** Implement a distinct timestamptz type/value,
   OID 1184, codecs, typmods, range/infinity behavior, real input/output and casts.
   Squeal already accepts UTC and America/Los_Angeles settings. Conversions must
   respect their actual semantics, including DST ambiguity, or reject unsupported
   cases explicitly. Process-global TZ changes and UTC substitution are not
   acceptable implementations. Pin zone data or use an audited library with an
   explicit supported range.
3. **Clock expressions and defaults.** CURRENT_TIMESTAMP and now() return
   timestamptz, not timestamp without time zone. Evaluate defaults from the current
   execution transaction's clock and convert to the destination type through the
   session zone. Preparing or creating a default must not retain a constant time
   for future transactions. Precision and prepared-plan behavior need their own
   PostgreSQL comparisons.

## Reference clock boundaries

Query, Parse, Bind, Execute and Describe refresh the statement clock. Sync, Flush,
Close and COPY data do not. Messages discarded after an extended-protocol error
are skipped before capture. These dispatch details are source-audited.

Live observations confirm:

- BEGIN keeps its transaction epoch across later requests and explicit Sync.
- Parse/Bind/Execute without Sync share the transaction epoch established by
  Parse. Parse followed by Sync ends that implicit transaction; a later Bind
  starts another, independently of when the statement was prepared.
- A query waiting on another session's lock retains its pre-wait statement and
  transaction times.
- A single PostgreSQL Query message containing multiple statements uses one
  message time, even if COMMIT starts a new transaction inside it. Squeal still
  rejects multi-command Query messages; this observation is future guidance.

Reference audit artifacts are under
`evidence/runs/20261207-current-timestamp-plan/`. Their disposable PostgreSQL
instance disables syncing and qualifies functional behavior only. Absolute clock
values from independent servers are not equality fixtures. Squeal storage and
crash-recovery qualification remain separate.
