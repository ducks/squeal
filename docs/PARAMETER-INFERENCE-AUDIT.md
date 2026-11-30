# Variable parameter inference audit

Audited the pinned PostgreSQL 18.7 source and 32 real Ruby pg
prepare/describe/execute probes. Inference is an analysis operation: it cannot use
parameter values, guessed sample rows or SQL interpolation.

## Source rules

src/backend/parser/parse_param.c implements a variable parameter slot array.
Each ParamRef captures the slot's type when the reference is transformed. A new
slot starts unknown. When an unknown parameter expression is coerced to a target
type, variable_coerce_param_hook updates that slot and that particular expression
node. It does not rewrite every earlier parameter occurrence. A slot already
resolved differently produces 42P08 with inconsistent types detail; a later
reference captures the known type and may undergo an ordinary cast instead.

check_parameter_resolution_walker verifies every transformed parameter node
against its final slot type. A previously unresolved node that differs from the
final type produces 42P08, could not determine data type. The caller separately
rejects any remaining unknown or unused gap slots with 42P18. These are different
failures, with different error locations. A global unification pass that rewrites
all parameter occurrences would erase observable analysis-order behavior.

src/backend/parser/analyze.c:transformSelectStmt processes FROM, then the target
list, then WHERE/HAVING, sorting/grouping/distinct, pagination, and finally
resolveTargetListUnknowns. For this supported subset, unresolved target outputs
become text after pagination is bound. Bare output ORDER BY names/ordinals can
resolve an unknown target earlier, when transformSortClause adds the sort key.
CASE/COALESCE and comparison operators add their own coercion contexts.

Explicitly supplied known types remain fixed even in variable-parameter mode.
Missing declarations can extend the array; zero OIDs request inference. This
variable path is distinct from the fixed explicit declaration path of slice007c.
Limits imposed by Squeal still apply before allocating an arbitrarily large
parameter slot array.

## Reproducible reference observations

```sh
nix-shell --run '~/discourse/bin/discourse-env python3 tests/inference_reference.py > evidence/runs/007d-inference-reference.json'
```

The command exited 0 with Ruby 4.0.9, pg 1.7.0, libpq 18.6 and reference server
PostgreSQL 18.7. It used a fresh loopback database, then stopped the process before
removing its temporary directory. The report records each prepare/describe/execute
outcome for inspection, rather than asserting every per-case outcome. These are
reference observations, not Squeal wire passes or unchanged-upstream score credit.
The retained observations are committed in
[007d-inference-reference.json](../evidence/milestones/007d-inference-reference.json).

| Query or context | Observed inferred types/result |
| --- | --- |
| SELECT $1, omitted declarations or explicit zero OID | text |
| SELECT $1, $1::int | 42P08, integer versus text, position 8 |
| SELECT $1::int, $1 | int4 |
| SELECT $1::int, $1::text | int4 parameter, ordinary text cast |
| SELECT $1::text, $1::int | text parameter, ordinary int4 cast |
| SELECT $1 IS NULL | 42P18 for $1, no position |
| SELECT $1 IS NULL, $1::int | 42P08, could not determine $1, position 8 |
| SELECT $1::int, $1 IS NULL | int4 |
| SELECT $2::int, no declarations | 42P18 for unused gap $1 |
| SELECT $2::int, initial text declaration for $1 | text, int4 |
| SELECT 1, initial unknown unused declaration | 42P18 for $1 |
| SELECT $1 = 1 | int4 |
| SELECT $1 = $2 | text, text |
| WHERE $1 or $1 IS TRUE | boolean |
| SELECT $1 AND $2 | boolean, boolean |
| COALESCE($1, 1), NULLIF($1, 1), GREATEST($1, 1) | int4 |
| COALESCE($1, $2), LEAST($1, $2) | text, text |
| CASE WHEN $1 THEN $2 ELSE 3 END | boolean, int4 |
| CASE WHEN true THEN $1 ELSE $2 END | text, text |
| SELECT 1 LIMIT $1 | int8 |
| SELECT $1 LIMIT $1 | 42P08, bigint versus text, position 8 |
| SELECT DISTINCT $1 LIMIT $1 | 42804, LIMIT expects bigint but receives text, position 26 |
| SELECT $1 ORDER BY $1 LIMIT $1 | Same 42804, position 29 |
| SELECT DISTINCT $1 ORDER BY $1 | text parameter and result |
| SELECT $1 = 1, $1 = true | 42883, integer = boolean, position 19 |
| SELECT COALESCE($1, $1::int) | int4 |

The CASE probe with an unresolved IS NULL predicate plus int/text result branches
fails its common-result type check first (42804), illustrating that arbitrary
post-hoc parameter checks cannot replace normal expression binding order.

This evidence does not cover arbitrary PostgreSQL types, polymorphic function
resolution, subqueries, DML inference or full operator-overload resolution.
Unsupported inference contexts must remain explicit. Squeal's internal typed
Value API and future wire decoding are separate layers; runtime values must not
participate in this inference pass.
