# Numeric input

PostgreSQL allows decimal digit separators between digits of the integer,
fractional and exponent parts. Binary, octal and hexadecimal integers
can have a separator immediately following the prefix. Squeal validates
the original string before removing separators and converts nondecimal
magnitudes using unsigned integer arithmetic. JSON number parsing and
SQL tokenization are unchanged. The existing byte limit applies before
separator removal and radix conversion.

Numeric casts use six significant digits for real inputs and fifteen
for double precision, independent of the session output setting.
Invalid numeric string literals in INSERT statements carry the position
of the literal. Precision overflow during a subsequent type modifier
check has no literal position.

## Evidence

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/numeric_input.py'
```

90 checks matched PostgreSQL 18.7. They include all num_input_test inserts
from the pinned numeric.sql, text output of the stored numbers, invalid
syntax diagnostics, constrained numeric casts and floating conversions. The output probe uses
an explicit text projection because Squeal omits source table and attribute
identifiers in the protocol metadata for a direct column selection.
This slice makes no claim of full numeric.sql compatibility.
