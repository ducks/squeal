# Callable type input functions

Slice 007i2h implements the actual input routines needed by type catalog metadata.
Calls use the same parsers as casts and text protocol input. Except for varcharin and timestamp_in,
each takes one cstring argument. All return NULL for NULL and have their pinned PostgreSQL identity
in the executable function inventory.

| Function | OID | Result |
| --- | --- | --- |
| boolin | 1242 | bool |
| charin | 1245 | internal char |
| namein | 34 | name |
| int2in | 38 | int2 |
| int4in | 42 | int4 |
| regprocin | 44 | regproc |
| textin | 46 | text |
| int8in | 460 | int8 |
| oidin | 1798 | oid |
| cstring_in | 2292 | cstring |
| varcharin | 1046 | varchar |
| timestamp_in | 1312 | timestamp |

`varcharin(cstring, oid, int4)` takes raw typmod as its third argument and applies
assignment length rules. `timestamp_in(cstring, oid, int4)` takes raw precision
(-1 or 0..6), with strict NULL handling and PostgreSQL infinity behavior.
See [timestamp](TIMESTAMP.md) for its supported input grammar. See [varchar](VARCHAR.md) for typmods and explicit casts.

For example, `boolin('yes')`, `int4in('0xff')` and `regprocin('boolin')`
execute real input routines. Their names now resolve as regproc values too.
Explicit text arguments need `::cstring`; input calls are not a new implicit
cast from text. Inferred parameters use OID 2275.

## Cstring boundaries

Cstring is a transient pseudo type (OID 2275, width -2), represented by validated
UTF8 without NUL. Text and binary wire formats carry the bytes without a trailing
terminator. Explicit conversions to/from text and name are supported; other
scalar conversions fail, including typed NULL casts. Input functions invoke
their parsers directly rather than pretending cstring-to-scalar SQL casts exist.

CString supports projection, NULL tests, COALESCE and CASE. It has no equality or
ordering operators: comparisons, IN, NULLIF, DISTINCT, ORDER BY and GREATEST/LEAST
are rejected. CREATE TABLE rejects cstring columns; catalog validation also
rejects a stored pseudo-type column even when the table has no rows.

## Shared parser corrections

Integer inputs now support PostgreSQL's 0x/0o/0b prefixes, digit separators,
signed bounds and ASCII whitespace. The overflow-versus-invalid-syntax error
precedence follows numutils.c. Integer casts and int4in/int8in share this parser.
OID input retains its separate unsigned rules, including leading-zero octal.

Boolean input now trims only ASCII whitespace. Rust's broader Unicode trimming
previously accepted nonbreaking spaces that PostgreSQL rejects. Casts and boolin
share the corrected behavior.

## Known gaps and next work

Squeal does not yet implement PostgreSQL's constant folding during Bind.
Immutable input calls with invalid arguments can therefore fail at Execute
instead of Bind. CString GREATEST/LEAST is rejected at Parse, while PostgreSQL
reports its missing comparison function during Bind. The differential harness
explicitly asserts six phase differences and excludes them from parity claims.
These extend the already recorded constant-cast planning gap; the error codes
and observable values in the supported cases remain independently tested.

Follow-up slice 007i2i builds [pg_type and pg_range](TYPE-CATALOGS.md) from these
real input identities and qualifies unchanged ActiveRecord initialization.
Follow-up 007i3 qualifies [adapter transactions and table reads](ADAPTER-OPERATIONS.md).
Discourse workload capture, model introspection and application boot remain open.
No upstream whole-file score increase is claimed.

## Validation

```sh
nix-shell --run 'make test lint test-sql test-named-wire test-extended-wire test-wire test-transactions test-storage test-upstream'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/ruby_client_probe.py'
```

92 Rust tests and six specification tests pass. The differential suite matches
711 SQL statements exactly (64 new), 98 new input-function protocol conversations,
one new result-header script and all prior comparisons. Named-wire (18), extended
wire (23), simple wire (14), transactions (7) and storage (22) pass.
The unchanged Ruby pg client qualifies; see
`evidence/milestones/007i2h-ruby-client.json`. The unchanged upstream boolean test
passes in `evidence/runs/1796227795696867560-1000413-squeal/report.json`.
The full upstream schedule was not rerun; its verified score remains 2/235.

References: PostgreSQL 18.7 pg_proc.dat, pseudotypes.c, numutils.c, bool.c,
parse_func.c and the existing per-type input sources. Tests launch a separate
pinned PostgreSQL reference; Squeal never forwards application SQL to it.
