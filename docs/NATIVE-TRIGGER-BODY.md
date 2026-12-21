# Native trigger-body interpreter

Squeal has an internal Rust compiler and interpreter for a bounded PL/pgSQL
trigger-body subset. It is not connected to SQL function declarations or trigger
attachments yet. The unchanged schema restore still stops at CREATE FUNCTION.

Bodies compile into ordinary procedural instructions, with no dispatch by
function name, table name or exception message. The compiler reuses the SQL lexer
and expression parser. Invocation uses the existing typed binder and evaluator.

Supported instructions are BEGIN/END blocks, IF/ELSIF/ELSE, RETURN NEW,
RETURN NULL, literal RAISE EXCEPTION (including the default severity spelling),
and the explicit NULL statement. A nested return exits the entire invocation.
RETURN NEW preserves the input row; RETURN NULL tells the future row writer to
skip it. RAISE returns P0001 with its actual message, including escaped `%%`.
Reaching the end without returning fails with 2F005.

Conditions support NEW fields, bounded scalar literals/casts, comparisons,
boolean operators, unary signs and IS predicates. False and NULL conditions do
not enter a branch. Each reached condition binds against that invocation's row
descriptor. A missing field in an unreachable statement does not fail; a missing
field in a reached expression fails even if boolean short-circuiting would avoid
reading its value. Field positions are resolved again for reordered descriptors.

Compilation checks syntax and the supported expression shapes, not the table's
field names or types. This preserves deferred row-field resolution. Unknown
string literals can be coerced to boolean by the SQL binder, but broader PL/pgSQL
assignment coercion of non-boolean conditions is explicitly unsupported.

## Bounds and exclusions

Bodies are limited to 64 KiB, 256 procedural instructions/branches and 32 nested
blocks/conditions. Expressions retain their own parser depth and token bounds.
The program is constructed by the compiler rather than deserialized as trusted
instructions. There are no loops, SQL statements, nested routine calls, mutable
variables or record assignments in this subset. Unsupported operations fail
explicitly, including RAISE substitutions/options/severities and RETURN OLD.

No catalog, storage format or SQL execution path changes in this slice. The
temporary dead-code annotation on the module allows component qualification
before durable routines consume it. Remove it during that integration. This
interpreter alone proves neither row publication atomicity nor trigger ordering;
the writer and trigger registry still need their own integration tests.

## Qualification

```sh
nix-shell --run 'make lint test test-trigger-body'
```

The live probe creates actual PostgreSQL 18.7 functions and BEFORE INSERT row
triggers. It compares the native interpreter with 180 invocation outcomes and
five creation-time syntax errors across 41 bodies, including all eight unchanged
bodies from the captured Discourse dump. Comparisons cover keep/skip results,
error codes, literal exception messages and missing-return messages. PostgreSQL's
error context and source-location fields are not claimed as equivalent.

The Rust reference comparison is normally ignored because it requires a fresh
live reference run. `make test-trigger-body` generates the observations and
explicitly executes that test; it does not silently pass without its input file.
Five ordinary Rust tests separately exercise control flow, descriptor changes,
unsupported syntax and resource limits. Raw PostgreSQL protocol observations and
component inputs are retained under `evidence/runs/20261220-native-trigger-body`.

This is component parity, not SQL trigger support or an additional upstream
regression-file pass. Next work is durable routine identity/body storage,
validation timing, and real trigger attachment and row-writer execution.
