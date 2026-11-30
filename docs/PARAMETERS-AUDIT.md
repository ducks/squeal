# Explicitly typed parameter audit

Audited PostgreSQL 18.7 source and a real Ruby pg prepare/describe/execute probe.
This slice implements the fixed, explicitly declared supported-type subset.
Parameter inference and wire-level Bind remain separate work.

## Source contracts

src/backend/parser/parse_param.c separates fixed parameter declarations from
variable declarations that can grow and infer types. fixed_paramref_hook resolves
the one-based parameter number to a declared OID and builds a PARAM_EXTERN node
with its parameter identity, type and source location. Zero, negative, missing
or invalid declared entries produce 42P02, `there is no parameter $n`.
An explicitly typed parameter remains that type when a query casts its value;
the cast's result type does not replace the parameter declaration.

src/backend/parser/scan.l accepts a dollar sign followed by decimal digits.
Leading zeros are accepted, so $01 refers to parameter 1. The index is parsed as
int32; overflow produces 42601 with `parameter number too large`. An identifier
immediately following the digits, such as $1abc, produces 42601 with
`trailing junk after parameter`. Quoted strings, quoted identifiers and comments
must retain their existing tokenization; a dollar sign inside them is not a
parameter. Squeal's smaller explicit parameter count limit is an implementation
resource boundary, not PostgreSQL's index range.

Parameter expressions are distinct from literals and from other parameter
numbers. Equal values supplied at execution do not make their syntax trees
identical for output-name ambiguity or DISTINCT ordering membership. Parameters
are row-independent expressions and may appear in LIMIT/OFFSET. They are not
column references for the prohibition on row-dependent pagination expressions.

src/backend/tcop/postgres.c checks Bind's value count against the analyzed
statement's declared parameter count before decoding values. It decodes each
value according to its declared type, including unused parameters. An execution
that returns no rows must not bypass parameter validation. Wire text/binary
decoding is not implemented by this internal typed-Value API; do not claim its
error text is a complete replacement for PostgreSQL input functions.

## Measured reference probe

The disposable probe used Ruby 4.0.9, pg 1.7.0, libpq 18.6 and PostgreSQL 18.7.
It initialized a fresh loopback database and terminated it before removing its
temporary data directory. No application database or container was touched.

```sh
nix-shell --run '~/discourse/bin/discourse-env python3 tests/parameter_reference.py > evidence/runs/007c-parameter-reference.json'
```

The tracked Python launcher invokes tests/parameter_reference.rb. The original
temporary-script invocation exited 0; the parent retained the same probe with
repository-relative paths using the command above. Its JSON report records
observations for inspection. It checks the reference server version and successful
probe completion, but does not assert every expected per-case outcome. The
Squeal engine tests independently assert the supported parameter contract.
The retained observations are committed at
[007c-parameter-reference.json](../evidence/milestones/007c-parameter-reference.json).
These describe the reference engine only and give Squeal no upstream pass credit.

The observed reference outcomes were:

| Probe | Observed result |
| --- | --- |
| SELECT $1 with int4 declaration and 7 | Parameter OID 23, field label ?column?, result OID 23, value 7 |
| SELECT $1::bigint with int4 declaration | Parameter OID remains 23; output OID 20 and label int8 |
| SELECT 1 with declared int4/text parameters | Both unused declarations retained by describe; supplied values accepted |
| Unused int4 value 2147483648 with LIMIT 0 | Execution call failed with 22003 before returning rows |
| Missing or extra supplied values | Execution call failed with 08P01 |
| SELECT $0 | Prepare failed with 42P02 at position 8 |
| SELECT $01 | Same declaration and value behavior as $1 |
| SELECT $2147483648 | Prepare failed with 42601 at position 8, parameter number too large |
| SELECT $1abc | Prepare failed with 42601 at position 8, trailing junk after parameter |
| SELECT DISTINCT $1 ORDER BY $1 | Prepared and executed |
| SELECT DISTINCT $1 ORDER BY $2 | Prepare failed with 42P10, despite equal supplied values |
| SELECT DISTINCT $1 ORDER BY 1::int | Prepare failed with 42P10 |
| SELECT 9 LIMIT $1 with int8 value 1 | Prepared and returned 9 |
| SELECT $1 with boolean declaration and NULL | Output OID 16 and NULL value |

Ruby's prepare API reaches PostgreSQL's variable-parameter Parse analysis, even
when the caller supplies explicit OIDs. PostgreSQL can infer or extend declarations
that the caller omitted. The measured cases above supply supported explicit types;
they do not establish parity for omitted/unknown declarations. Squeal's current
fixed-list rejection is deliberate and follows the fixed parser-hook contract.

The internal Squeal value validator also needs explicit int4 range, NUL-free text,
aggregate payload and declaration-count limits. Rust string validity handles UTF8
internally; future wire decoding must independently validate incoming bytes.
NULL is valid for every supported parameter type. No text interpolation, generated
SQL literals or guessed parameter values should participate in preparation.
