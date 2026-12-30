# Numeric interval construction (456)

make_interval accepts positional arguments followed by named arguments
with either := or =>. Missing fields default to zero. The evaluator
checks intermediate year and week products, rounds seconds to the
nearest microsecond with ties to even, and rejects overflow and infinity.

Run in the project Nix shell with the pinned PostgreSQL 18.7 build.

```sh
cargo build --bin squeal && python3 tests/make_interval.py
make lint
```

All 38 comparisons matched, including every upstream make_interval query,
null propagation, nonconstant input and invalid argument lists. Strict
lint passed on Rust 1.86 and 1.99.1. The first unchanged interval difference
moved to field extraction. Named argument support here is specific to
make_interval. Error signatures may label complex expressions as unknown
when argument names prevent binding.

## Token handling (458)

The initial combined release at db08c9bc lost name, case, portals_inflight
and indirect_toast. Grouping the two punctuation characters in the shared
tokenizer interfered with PL/pgSQL assignments and parse_ident. The
constructor now checks adjacency locally. The test includes both function
calls in a single SELECT.

```sh
cargo build --bin squeal && python3 tests/make_interval.py && python3 tests/parse_ident.py && python3 tests/portal_startup.py
make lint
```

All 39 constructor, 42 identifier and 31 portal startup comparisons matched
PostgreSQL 18.7. The named argument and error signature limits above remain.
The standalone release rerun is recorded in the compatibility report.
