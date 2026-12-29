# Numeric text input

PostgreSQL allows decimal digit separators between digits of the integer,
fractional and exponent parts. Binary, octal and hexadecimal integers
can have a separator immediately following the prefix. Squeal validates
the original string before removing separators and converts nondecimal
magnitudes using unsigned integer arithmetic. JSON number parsing and
SQL tokenization are unchanged. The existing byte limit applies before
separator removal and radix conversion.

## Evidence

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/numeric_input.py'
```

72 checks matched PostgreSQL 18.7. They include all num_input_test inserts
from the pinned numeric.sql, text output of the stored numbers, invalid
syntax diagnostics and constrained numeric casts. The output probe uses
an explicit text projection because Squeal omits source table and attribute
identifiers in the protocol metadata for a direct column selection.
This slice makes no claim of full numeric.sql compatibility.
