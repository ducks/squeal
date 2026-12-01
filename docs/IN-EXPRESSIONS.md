# Scalar IN expressions

Slice 007i2a adds IN and NOT IN over nonempty scalar expression lists. It supports
the existing boolean, int4, int8 and text types, typed/unknown NULLs, table columns
and fixed or inferred parameters. Lists are capped at 128 elements; expression
nesting retains the existing 64-level bound. Subqueries and row constructors
remain unsupported. Chained IN requires explicit parentheses.

## Binding and execution

The source basis is PostgreSQL 18.7 `transformAExprIn` in
`src/backend/parser/parse_expr.c` and `ExecEvalScalarArrayOp` in
`src/backend/executor/execExprInterp.c`.

Binding transforms the left operand and every list item before evaluation.
With multiple non-column items and a compatible common type, those items form
one membership group. Remaining column-containing items become separate equality
comparisons. Without a compatible common type, all items use separate comparisons.
Unknown literals are validated during coercion; NULLs follow three-valued logic.
NOT IN negates a definite membership result and preserves unknown results.

The grouped path coerces an inferred left parameter before binding remaining
comparisons. The fallback uses independent parameter occurrences, preserving
PostgreSQL's inconsistent-inference errors. The left expression is retained once,
rather than copied into every comparison. All grouped right operands evaluate
even after a match; subsequent comparison groups may short-circuit. Evaluation
retains only the current scalar value rather than allocating a SQL array.

The existing planner limitation remains: some constant casts fail at PostgreSQL
Bind but Squeal Execute. A dedicated differential assertion preserves that phase
difference and checks the matching 22P02 error, separately from matching cases.
This slice does not claim PostgreSQL optimizer or constant-folding parity.

## Validation and adapter progress

`tests/in_cases.py` adds 35 exact SQL comparisons, bringing the differential suite
to 413, plus 13 matching protocol conversations and one explicit planner-gap
check. Rust tests cover list/nesting bounds, complete binding and inference.
The full unit suite has 75 Rust tests and six bootstrap tests. Named, extended,
settings and simple-wire suites and transaction regressions pass; lint passes.

The real [ActiveRecord probe](../evidence/milestones/007i2a-activerecord.json)
now parses its type-discovery IN expression and fails at the missing pg_type
relation (42P01). It is still blocked. Real type catalogs and LEFT JOIN remain
part of the incomplete parent slice 007i2.

A fresh unchanged 235-file diagnostic completed with two exact, qualified
passes, boolean and comments. It did not increase the compatibility score.
The report classifies test_setup as failed and 232 files as blocked by failed
prerequisites; those files also produced raw mismatches. This is not evidence
that fixing setup alone would make them pass.
The raw run is `evidence/runs/1796083909647957554-3860603-squeal/`; its report
records the working-tree revision and exact binary hash, before the final
chained-IN syntax guard. See the [compact diagnostic evidence](../evidence/milestones/007i2a-core-diagnostic.json).

```sh
nix-shell --run 'cargo fmt && make test && make lint && make test-sql && make test-upstream'
nix-shell --run 'make test-named-wire && make test-extended-wire && make test-settings-wire && make test-transactions && make test-wire'
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/activerecord_probe.py'
nix-shell --run 'cargo run -- run --engine squeal --server target/debug/squeal --profile core-diagnostic --timeout-secs 120'
```

The diagnostic's exit 1 is the expected mismatch result, not a timeout or crash.
