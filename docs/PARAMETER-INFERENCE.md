# Parameter type inference

Variable-parameter SELECT preparation is a separate API from fixed declarations.
It accepts omitted declarations or Unknown entries and resolves supported scalar
types from query context, without parameter values. Explicit known types remain
fixed. The fixed-declaration API retains its earlier missing-declaration behavior.

Inference follows binding order rather than globally substituting one final type
into every occurrence. Each parameter occurrence captures the slot type when it
is bound; coercion can resolve an unknown occurrence and its slot. Earlier nodes
are checked against the final slot afterward. Consequently, the order of repeated
references can affect whether PostgreSQL accepts the query. Bare output unknowns
resolve to text only at the appropriate output-resolution stage.

The supported contexts are the existing scalar casts, boolean predicates,
comparisons, common-type expressions, CASE and pagination. Remaining unresolved
slots and unused gaps fail explicitly. Type inference never examines supplied
values, does not use SQL interpolation, and must finish before description or
execution. The parameter count, individual-value and aggregate payload limits
remain in force. Runtime values are checked against the inferred types exactly as
they are against fixed types.

This does not implement arbitrary PostgreSQL types, polymorphic functions,
subqueries, DML inference or the wire protocol. PostgreSQL's variable-parameter
Parse path is broader than this supported SQL subset. See the
[source and real reference audit](PARAMETER-INFERENCE-AUDIT.md) for observed
type/error ordering and the difference between inference and runtime decoding.

## Validation

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

Actual engine tests inspect inferred types and output metadata before values are
supplied, then execute typed values. Reference observations come from the real pg
driver against a fresh PostgreSQL 18.7 instance. They are separate from Squeal
wire qualification and unchanged-upstream test counts.

Validation on 2026-11-30 passed 38 Rust tests (eight new inference tests), six
bootstrap tests, 363 differential statements and scripts, 14 wire tests, seven
transaction tests and 16 storage tests. The initial combined command passed
tests, then exposed redundant lint expectations. After removing those annotations,
`nix-shell --run 'make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'`
exited 0. The unchanged boolean run is retained at
evidence/runs/1796056155059517448-1030006-squeal/report.json, before commit.
Whole-test coverage remains 2/235. Thirty-two real reference observations are
committed separately in evidence/milestones/007d-inference-reference.json.
