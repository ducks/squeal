# ActiveRecord table and transaction qualification

Slice 007i3 qualifies bounded operations through the unchanged PostgreSQL adapter:
typed table reads, prepared reuse, commit, rollback and recovery from a failed
transaction. Both isolated engines pass, and the harness compares their complete
nonempty outcomes for equality. No Squeal engine change was needed for this gate.

The probe uses ActiveRecord 8.1.4.1, Ruby 4.0.9, pg 1.7.0 and libpq 18.6. Reference
PostgreSQL is the pinned 18.7 build. Evidence is retained in
`evidence/milestones/007i3-activerecord-operations.json`, including query
notifications, SQLSTATEs, runtime versions and the Squeal binary hash.

## What passed

- Adapter-issued CREATE TABLE and INSERT set up three synthetic rows with int4,
  int8 minimum/maximum values, UTF8 text, empty text, booleans and NULLs.
- `exec_query` rows and `cast_values` match expected Ruby values and classes.
  Parameterized table reads return the correct rows and an empty missing-row result.
- Eight executions reuse one named prepared statement across successful and
  failed transaction scenarios.
- A materialized transaction sees its new row internally and commits it. An
  ActiveRecord::Rollback removes its inserted row.
- A stored text column cast to integer fails during execution with 22P02. A
  subsequent read in that failed transaction returns 25P02. Explicit rollback
  removes the transaction's pending write.
- Letting the execution error escape the block triggers the adapter's automatic
  rollback. A subsequent transaction commits successfully, and prepared reads
  still work.
- The exact observed control sequence is five BEGIN commands, two COMMITs and
  three ROLLBACKs. This verifies actual commands rather than assuming lazy
  transaction blocks reached the server. The adapter reports zero open
  transactions afterward, with unchanged driver object identity and backend PID.

The error reads a stored row, so it does not rely on the engines agreeing about
constant-folding timing. Reads use exec_query to avoid query-cache hits. The probe
does not patch the adapter or replace any commands it issues.

## Harness and reproduction

```sh
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

`test-activerecord` builds Squeal and runs `activerecord_probe.py --operations`.
Without the flag, the original initialization probe still runs. Both modes retain
server logs, raw Ruby reports and stderr under `evidence/runs`, and return nonzero
when qualification fails. The operations mode requires both engines to pass and
their outcomes to match; matching partial failures cannot qualify.

The wrapper supplies the installed local Ruby/gem environment, not a portable
dependency pin. Servers use temporary data directories and explicit loopback
endpoints, with ambient PG variables cleared. Both processes are terminated and
waited for after the run. No existing application database is used.

Direct probe commands used for this qualification:

```sh
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/activerecord_probe.py --operations'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/activerecord_probe.py'
nix-shell --run 'make test lint test-sql test-named-wire test-extended-wire test-transactions test-storage'
```

Both adapter modes pass. The regression checks pass: 98 Rust tests, six
specification tests, 732 exact SQL comparisons and existing differential protocol
scripts, 18 named-wire tests, 23 extended-wire tests, seven transaction tests and
22 storage tests. A pre-existing formatting mismatch in catalog_tests.rs was
corrected before the final lint check. No upstream suite was rerun in this slice.

## Scope and next milestone

The 007i adapter gate is complete within this supported SQL/type subset. This is
adapter-level SQL, not ActiveRecord model schema introspection. Savepoints, nested
transactions, custom isolation, ROLLBACK AND CHAIN, schema migration APIs and
connection-pool concurrency are not qualified by this probe. Existing driver,
transaction and recovery tests remain separate evidence.

Next is 011a: pin an isolated Discourse environment, seed a synthetic forum and
capture actual cold boot and anonymous requests against reference PostgreSQL.
Include restricted-content controls and preserve internal writes. The resulting
queries should determine import and engine work under 011b. No Discourse boot,
logical import, endpoint or model-compatibility claim follows from this probe.

No upstream regression score increase is claimed. The verified whole-file score
remains 2/235, independently of these real-client milestones.
