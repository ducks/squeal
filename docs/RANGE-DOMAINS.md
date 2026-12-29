# Integer range domain checks

Slice 420 adds int4range domains with an optional single comparison on
lower(value) or upper(value) against a signed int4 constant. The supported
operators are <, <=, > and >=. The stored constraint sees canonical bounds.
SQL NULL, empty ranges and missing endpoints produce unknown and pass CHECK.
Other expressions and user-named constraints remain outside this slice.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/range_domains.py'
TMPDIR=/tmp nix-shell --run 'make lint && python3 tests/enum_domains.py && python3 tests/range_operators.py'
```

All 21 comparisons matched the pinned server, including all four original
restrictedrange commands, inclusive upper bound normalization, column writes,
constraint diagnostics and the same checks after reopening the store.
Range types over a domain require separate dependency tracking.
