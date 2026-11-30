# Explicitly typed SELECT parameters

This internal foundation prepares SELECT expressions containing positional
parameters such as `$1` and `$2`. The caller declares each parameter's type before
preparation, then supplies values separately at execution. Parameter nodes remain
distinct from literal nodes through binding and evaluation; SQL text is never
rewritten with values. Describing a prepared query requires no parameter values.

Supported declarations are boolean, int4, int8 and text. NULL is valid for any
declared supported type. Unknown-type inference is not implemented in this slice.
A separate [variable-parameter preparation path](PARAMETER-INFERENCE.md) is added
by slice 007d; this fixed-type API retains its explicit declaration contract.
A cast in the query changes its expression result, not the declared parameter's
type. Repeated references share a parameter index; different indexes remain
different expressions even when their runtime values happen to match.

Before evaluating the query, execution validates the entire supplied parameter
list, including unused declarations and queries with LIMIT 0. It checks count,
value kind, int4 range, NUL-free text and the aggregate payload budget. Parameters
can occur in supported scalar expressions, predicates, table-function arguments,
joins, ordering and pagination. Values do not alter the prepared output schema.

Declarations are limited to 128 parameters, text values to 1 MiB each, and the
combined parameter payload to 32 MiB. Result projections and sort keys check
their cumulative payload incrementally, so repeating a large parameter cannot
allocate an entire oversized row before the result limit is enforced. These are
execution bounds, not a total process RSS guarantee.

The existing catalog borrow still scopes a plan to an immutable catalog view.
This is not yet SQL PREPARE, wire Parse/Bind, session statement retention or DML
preparation. Ruby pg parameterized execution remains unsupported until the
extended protocol and its transaction boundaries are implemented. Wire text and
binary decoding, inferred types, schema invalidation and remote readiness remain
separate work. Whole unchanged-upstream coverage is not increased by this slice.

## Validation

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-wire && make test-transactions && make test-storage && make test-upstream'
```

Actual engine tests prepare with declarations, inspect metadata before values
exist, then execute with typed inputs. They cover NULLs, repeated references,
SQL-looking text data, type and resource failures, and parameter identity during
DISTINCT and ORDER BY. Existing differential SQL and wire/storage tests protect
nonparameterized behavior. The [reference audit](PARAMETERS-AUDIT.md) records
PostgreSQL fixed-parameter semantics and any separately measured probes.

The validation command exited 0 on 2026-11-30: 30 Rust tests (including eight
parameter tests), six bootstrap tests, 363 PostgreSQL differential statements and
all comparison scripts, 14 wire tests, seven transaction tests, 16 storage tests,
formatting and Clippy passed. The unchanged boolean report is retained at
evidence/runs/1796052611329680307-575306-squeal/report.json, recorded before commit
with a dirty working tree. Qualified unchanged-upstream coverage remains 2/235.
Fifteen separately executed PostgreSQL parameter observations are retained in
evidence/milestones/007c-parameter-reference.json; they are reference evidence,
not Squeal wire-protocol passes.
