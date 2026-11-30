# Session settings reference audit

For `007i1`, `tests/settings_reference.py` records 31 real PostgreSQL 18.7
conversations in `evidence/runs/007i1-settings-reference.json`. These establish
reference behavior, not Squeal passes. Each conversation uses a fresh connection
to a disposable loopback-only cluster; the runner verifies the server version,
bounds reads, and terminates/waits for the server before cleanup.

```sh
nix-shell --run 'python3 tests/settings_reference.py > evidence/runs/007i1-settings-reference.json'
```

## Names, defaults, values, and metadata

SHOW returns one text column, OID 25, length/typmod -1, no relation attribution,
and command tag SHOW. The column uses canonical setting spelling:

| Column/report name | Default in this isolated reference | Tested values |
| --- | --- | --- |
| client_min_messages | notice | error, notice, debug, info, DEFAULT/RESET |
| standard_conforming_strings | on | off, true, yes, 1, RESET |
| IntervalStyle | postgres | iso_8601, sql_standard, postgres_verbose, postgres |
| TimeZone | UTC | UTC, America/Los_Angeles |
| search_path | `"$user", public` | public, RESET |
| DateStyle | ISO, MDY | Postgres, MDY; ISO, MDY |

Client message level `debug` canonicalizes to `debug2`; `info` remains `info`.
Pinned `guc_tables.c` additionally enumerates debug5 through debug1, log, notice,
warning, error, plus the hidden accepted aliases debug and info. Invalid enum
values yield 22023. Invalid Boolean text yields 22023 with a Boolean-value
message. Unknown setting names yield 42704. SET/RESET to an unchanged value
does not produce a redundant ParameterStatus.

Changing standard_conforming_strings actually changes literal parsing. With
on, `'a\nb'` retains a literal backslash plus n; with off it contains a newline
and emits warning 22P06. RESET restores on. A slice that only supports on must
reject off explicitly, rather than accepting it while preserving on semantics.
The same principle applies to recognized but unsupported timezone/search-path
values. Distinguish bounded unsupported behavior from PostgreSQL invalid-value
behavior in tests and docs.

## Transaction behavior

Normal SET inside BEGIN takes effect immediately, survives COMMIT, and is
restored to the previous value by ROLLBACK or transaction error. SET LOCAL also
takes effect immediately, but is restored on either commit or rollback.

The mixed-operation cases matter: normal SET followed by SET LOCAL commits the
normal SET value; SET LOCAL followed by normal SET commits the latter value.
A bounded top-level implementation can track the before-transaction value,
current value, and value to keep on successful commit. This is not enough for
savepoints, which remain outside this slice.

SET LOCAL outside an explicit block warns 25P01, but the warning does not mean
the setting was ignored. A standalone simple Query finishes its transaction
immediately, so a later SHOW sees the original value. In extended protocol,
SET LOCAL as the first Execute warns but a subsequent SHOW before Sync sees
the local value. Sync then restores the original value. If a SELECT has already
executed in that implicit cycle, SET LOCAL applies without the warning because
the pipeline is an implicit transaction block.

An invalid SET inside an explicit block fails the transaction. Subsequent SHOW
returns 25P02 until exit. Settings restore at abort, not only after a later
ROLLBACK command; the ParameterStatus evidence below makes this visible even
while ReadyForQuery reports E.

## ParameterStatus timing and filtering

The tested reportable parameters are standard_conforming_strings,
IntervalStyle, TimeZone, DateStyle, and search_path. PostgreSQL 18.7 reports
search_path changes. client_min_messages does not emit ParameterStatus.

- Simple Query SET: CommandComplete, changed ParameterStatus, ReadyForQuery.
- Simple Query ROLLBACK restoring a reported value: CommandComplete, restored
  ParameterStatus, ReadyForQuery.
- Extended Execute plus Flush: CommandComplete, without a ParameterStatus.
  At Sync, the current changed ParameterStatus precedes ReadyForQuery.
- Extended SET LOCAL changed and restored within one implicit cycle: no
  ParameterStatus if the final value equals the last reported value.
- Extended ordinary SET followed by a Parse error before Sync: likewise no
  ParameterStatus when rollback restores the last reported value.
- Explicit SET TimeZone to LA, Sync: report LA then ReadyForQuery T. A later
  failing Parse followed by Sync reports restored UTC then ReadyForQuery E.
  A subsequent ROLLBACK does not repeat that unchanged UTC report.

Keep last-reported values separately from transactional settings. Reporting each
mutation eagerly would be observably wrong; compare canonical final values at
the readiness boundary and coalesce changes. Flush only flushes already queued
responses; it does not force GUC reporting or commit a cycle.

At default notice, duplicate BEGIN and COMMIT outside a block emit warnings
25001 and 25P01. With client_min_messages = error those notices are suppressed,
but a real SQL error still reaches the client. Source `elog.c` also explicitly
always permits INFO to the client, independent of this threshold; this is a
source observation beyond the warning cases in the probe.

## Preparation phases

| Statement | Parse/Describe/Bind | Execution |
| --- | --- | --- |
| SET valid name/value | Success, NoData descriptions | Applies setting, SET tag |
| SET unknown name | Success, NoData descriptions | 42704 |
| SET invalid value | Success, NoData descriptions | 22023 |
| RESET unknown name | Success, NoData descriptions | 42704 |
| SHOW known name | Success, one canonical text-column description | Reads value, SHOW tag |
| SHOW unknown name | Parse fails 42704 | Not reached |

Do not validate SET values by mutating session state during preparation.
SHOW needs name resolution early to establish its result descriptor, but that
descriptor must not freeze the value subsequently read at execution.

## Pinned source basis

Paths below are under `.cache/reference/postgresql-18.7/`:

- `src/backend/utils/misc/guc_funcs.c`: `ExecSetVariableStmt` warns for LOCAL
  outside a block, then still calls `set_config_option`; `GetPGVariableResultDesc`
  resolves the canonical name and constructs the text descriptor for SHOW.
- `src/backend/utils/misc/guc.c`: stacked GUC_SET, GUC_LOCAL, and GUC_SET_LOCAL
  state plus `AtEOXact_GUC` implement commit/abort restoration. Reporting flags
  queue changes; `ReportChangedGUCOptions` compares against `last_reported`.
- `src/backend/utils/misc/guc_tables.c`: accepted enums, canonical parameter
  names, defaults, and GUC_REPORT flags.
- `src/backend/tcop/postgres.c`: calls `ReportChangedGUCOptions` in the
  send_ready_for_query path before ReadyForQuery, not after every Execute.
- `src/backend/utils/error/elog.c`: applies client message thresholds.

No application database or container was used. Settings inventory, RESET ALL,
savepoints, role/database defaults, custom GUC namespaces, and unrestricted
timezone/search-path/date parsing are not established by this bounded audit.
