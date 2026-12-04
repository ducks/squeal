# Double precision

Slice 011b6 is qualified. The retained Discourse snapshot contains 49 non-NULL
float8 values across posts, topics, post_action_types and user_stats. These are
ordinary database values that must survive import and reads unchanged.

The implementation uses `double precision` / `float8`, OID 701, eight-byte
binary values, and an executable `float8in(cstring)` input routine. Durable
storage keeps IEEE bits as an unsigned integer, preserving negative zero,
infinities and NaN payloads instead of relying on JSON number support.

SQL ordering follows PostgreSQL: NaNs compare equal and sort above infinity;
positive and negative zero compare equal. This ordering is shared by ordinary
comparisons, ORDER BY, DISTINCT, joins, IN, and minimum/maximum expressions.
Integer casts round ties to even and check bounds before conversion.

Text input uses the platform's C-locale `strtod_l`, with a private locale and
explicit error checks. This matches the Linux reference's accepted hexadecimal
and NaN spellings without changing process or thread locale. Nonzero subnormal
values remain valid; underflow to zero and overflow to infinity report 22003.

The shortest output path uses a Rust adaptation of Ryu with PostgreSQL's
midpoint exclusion and notation rules. The vendored code retains its Boost
license. `extra_float_digits` is a transactional session setting from -15 to 3:
positive values select shortest output; nonpositive values use rounded
significant-digit formatting. Both wire output and SQL string casts receive the
current session context.

General numeric literals, arithmetic, numeric/decimal and float4 are separate
work. This slice does not qualify Discourse import or boot.

## Prepared-expression limitations

Squeal does not implement PostgreSQL's custom-plan constant folding. Six explicit
guards record invalid constant float-to-integer casts failing at PostgreSQL Bind
but Squeal Execute. A seventh guard records a parameter-only float-to-text cast:
PostgreSQL folds it at Bind with the setting then in effect; Squeal evaluates it
at Execute. Changing extra_float_digits between those steps can change that text
value. These are unscored gaps, not exact protocol matches. Column-based casts
and raw float row output use execution-time settings on both engines, including
SET LOCAL and rollback, and have a separate exact comparison.

## Validation commands

```sh
nix-shell --run 'make test lint test-sql test-wire test-extended-wire test-named-wire test-transactions test-settings-wire test-storage'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

The formatter check uses 18,192 systematic and deterministically randomized IEEE
bit patterns for shortest output and 544 values at each of the 16 legacy settings.
All 26,896 comparisons check both wire text and SQL text casts against PostgreSQL
18.7. Crash recovery checks preserve binary bits through WAL and checkpoints,
including signed zero, subnormals, infinities and NaN payloads.

The full run passes 109 Rust tests, 15 Python tests, 1,038 exact SQL comparisons,
85 float8 protocol conversations, three float8 persistent scripts and all prior
protocol cases. Simple wire (14), extended wire (23), named wire (18),
transactions (7), settings (18) and storage (27) pass. Actual ActiveRecord typed
reads and prepared float parameters match the reference. Seven planner guards
remain unscored as described above. See
[recorded evidence](../evidence/milestones/011b6-float8.json).
The whole upstream score remains 2/235; this slice did not rerun that schedule.
