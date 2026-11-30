# Extended protocol reference audit

For `007g`, `tests/extended_protocol_reference.py` records 40 independent
unnamed-protocol conversations against a disposable PostgreSQL 18.7 cluster.
Evidence: `evidence/runs/007g-protocol-reference.json`. These are reference
observations, not 31 Squeal compatibility passes.

```sh
nix-shell --run 'python3 tests/extended_protocol_reference.py > evidence/runs/007g-protocol-reference.json'
```

The launcher verifies `server_version_num`, creates and removes a temporary
cluster, uses only loopback, and terminates/waits for its server on failure.
It never connects to an existing database. Conversations retain frontend and
backend payload hex, decoded errors, command tags, parameter OIDs, row metadata,
and value bytes. Reads have size, count, and time bounds. Flush after individual
messages exposes intermediate replies without accidentally sending Sync.

## Measured normal behavior

| Operation | Observed response |
| --- | --- |
| Parse | ParseComplete; no execution or ReadyForQuery |
| Describe statement | ParameterDescription then RowDescription or NoData |
| Bind | BindComplete; no execution or ReadyForQuery |
| Describe portal | RowDescription or NoData, without ParameterDescription |
| Execute SELECT | DataRow then CommandComplete; no RowDescription |
| Execute exhausted SELECT again | No rows; `SELECT 0` |
| Execute completed INSERT again | 55000, portal cannot be run; earlier uncommitted insert rolls back |
| Close absent statement or portal | CloseComplete, success |
| Sync after implicit work | ReadyForQuery I |
| Empty statement | Parse/Bind succeed; statement description has zero parameters and NoData; portal description NoData; each Execute returns EmptyQueryResponse |

Declared parameter OIDs `[16,23,20,25]` remain boolean, integer, bigint, text.
Partial declared `[0]` plus target casts infers `[23,20,16,25]` and reports them
in ParameterDescription. NULL values remain NULL. Statement RowDescription
uses text format codes; portal RowDescription reflects Bind result formats.

Both text and binary inputs/results work for the four tested types. Binary
integers use signed network byte order with widths four and eight. Boolean
input byte `02` is accepted as true and outputs `01`; it is not restricted to
canonical input bytes 00/01. Binary text retains UTF-8 bytes without a trailing
NUL. The recorded binary row for true, -42, 2147483648, and `café` is
`01`, `ffffffd6`, `0000000080000000`, `636166c3a9`.

## Measured validation order

| Case | Phase and SQLSTATE |
| --- | --- |
| Supplied parameter count differs from statement | Bind, 08P01 |
| More than one parameter format, count differs from values | Bind, 08P01, before decoding bad values |
| Unsupported input format 2 | Bind, 22023, including NULL parameter |
| Short binary integer payload | Bind, 08P01 |
| Long binary integer payload | Bind, 22P03 |
| Invalid integer text | Bind, 22P02 |
| Embedded NUL in text integer | Bind, 22021 |
| Invalid UTF-8 or embedded NUL in binary text | Bind, 22021 |
| Result format count greater than one differs from columns | Bind, 08P01 |
| Invalid integer input plus bad result format count | Input decoding wins, Bind 22P02 |
| Unsupported result format 2, SELECT producing a row | Bind succeeds; Execute fails 22023 |
| Unsupported result format 2, SELECT LIMIT 0 | Bind succeeds; Execute succeeds with `SELECT 0` |
| Multiple SQL statements in Parse | Parse, 42601 |
| Nonexistent declared type OID 999999 | Parse, XX000, cache lookup failure |

The nonexistent-OID result is recorded faithfully; it does not require Squeal
to manufacture an internal cache error. Unsupported types should follow the
declared bounded-support contract. Likewise, a security bound may reject a
frame before PostgreSQL's semantic validation stage; document that boundary
instead of claiming exact precedence beyond the tested inputs.

## Measured lifetimes

- Replacing the unnamed statement with Parse preserves the already-bound
  portal. That portal executes its original SELECT 1; a new Bind executes the
  replacement SELECT 2.
- Closing the unnamed statement preserves its existing bound portal. The
  portal still executes, while Describe statement returns 26000.
- Closing the portal preserves its statement. Execute then returns 34000.
- Successful implicit Sync removes the portal but retains the prepared
  statement. A new Bind can reuse it. Sync within an explicit BEGIN retains
  the portal, which remains describable and executable.
- Bind decoding failure removes the portal but retains the prepared statement.
  After Sync, Describe statement and a fresh successful Bind work.
- Failed unnamed Parse replacement removes the previous unnamed statement;
  error cleanup also removes the portal. After synchronization, Describe
  statement returns 26000 and Describe portal returns 34000.
- Unresolved parameter Parse (`SELECT $1 IS NULL`) fails 42P18 and likewise
  leaves no statement; subsequent Describe statement returns 26000.
- After Parse followed by Sync, Describe statement starts a fresh transaction
  command. An observer querying `pg_stat_activity.xact_start IS NOT NULL` sees
  false before Describe, true after its flushed response, then false after Sync.
- In a failed explicit block, Describe a SELECT statement fails 25P02 before
  sending any ParameterDescription. Parse an empty statement succeeds, and its
  statement description sends ParameterDescription plus NoData, but its Bind
  fails 25P02. Parameterless COMMIT and ROLLBACK both Parse and Bind successfully;
  Describe statement sends ParameterDescription plus NoData, Describe portal
  sends NoData, Execute returns ROLLBACK, and Sync reports I. The source guard
  restricts data-returning descriptions, not all descriptions in failed blocks.

All error conversations synchronize before retrying. The separate 007f audit
establishes transaction rollback and discard-until-Sync behavior.

Idle COMMIT and ROLLBACK each prepare and bind successfully with NoData.
Execute emits warning 25P01 followed by its command tag; Sync reports I. Do
not confuse transaction-command ownership acquired during Parse with an
implicit transaction block promoted by a preceding Execute. That distinction
affects transaction-control warnings even though both require private state.
The same 25P01 notice followed by COMMIT is measured when an earlier SELECT
has only been parsed, then replaced by Parse COMMIT without any prior Execute.

## Source cross-check

Paths are relative to the pinned PostgreSQL 18.7 source:

- `src/backend/tcop/postgres.c`: `exec_parse_message` replaces the unnamed
  statement; `exec_bind_message` checks parameter format/count relationships
  before decoding, decodes all parameters before reading result formats, and
  checks consumption of each binary parameter. Describe/Close handlers keep
  statement and portal identities separate. Parse starts a transaction command;
  failed-block transaction-exit statements have special permission checks.
- `src/backend/tcop/pquery.c`: `PortalSetResultFormat` validates result count
  and stores formats. `PortalRun` reports rows processed in that execution,
  explaining `SELECT 0` on the exhausted portal.
- `src/backend/access/common/printtup.c`: row output setup rejects unsupported
  result format codes while executing rather than Bind. With zero output rows,
  that setup is not reached and an invalid format can remain unused.
- `src/backend/utils/adt/bool.c`: `boolrecv` reads one byte and treats any
  nonzero value as true.
- `src/backend/tcop/postgres.c` and `src/backend/access/transam/xact.c`:
  transaction cleanup owns portal destruction; successful explicit Sync is
  not a transaction end. See the 007f plan and raw-wire evidence.

## Client gate and remaining limits

The real Ruby baseline should require `exec_params` success and recovery on the
same connection, removing the earlier accepted fatal unsupported path. Add
parameterized writes with rollback, four supported types including NULL and
UTF-8, binary value/result checks, and parameter decoding error recovery.
Named `pg.prepare` is outside this unnamed slice and should not quietly become
a gate requirement. Root owns those baseline edits.

These probes do not establish named statement support, portal suspension,
COPY, cancellation, malformed outer frame recovery, arbitrary type codecs,
or complete cache invalidation. Exact source line fields in PostgreSQL errors
are evidence, not a Squeal response contract. Capacity bounds and unsupported
features must remain explicit failures rather than ignored messages.
