# Custom multiranges

The range aggregate now resolves a custom range to its registered
multirange. The catalog must contain both identities and the subtype must
match. This preserves old databases in which no companion was allocated
and a later type may already use the next OID. Such ranges still reject
range_agg. New integer, unconstrained integer domain and float8 ranges
join C-collated text ranges in allocating a companion. The allocator
reserves both identities in transactions.

Nonempty custom values store the component kind with a bounded canonical
literal. Empty values and numeric multiranges retain their original
string encoding. Recovery checks the components against the column type,
rejects noncanonical text and rejects overlaps and adjacency. Dropping a
range with a dependent multirange column fails.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/custom_multiranges.py'
TMPDIR=/tmp nix-shell --run 'python3 tests/range_aggregates.py && python3 tests/text_multirange.py && python3 tests/user_ranges.py && python3 tests/domain_range_subtype.py && python3 tests/multirange_storage.py && python3 tests/range_subtypes.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal multirange'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

Each layout passed 199 observations against PostgreSQL 18.7, with
append checkpointing every commit and preallocated storage reopening
before the 1000-commit checkpoint. They include the 19 original statements
at lines 573–580, 645–649, 655–658 and 673–681 of multirangetypes.sql.
The test compares rows, column names, command tags, notice messages and
SQLSTATE. It checks aggregate result OIDs against each server's pg_type.
Both Rust 1.86.0 and 1.99.1 passed strict lint. Three multirange storage
unit tests passed, including custom identity and malformed record checks.

Adjacent suites passed 233 range aggregate and 19 domain subtype checks,
plus 93 text multirange, 41 user range, 212 numeric multirange storage
and 110 range subtype comparisons per layout.

## Remaining gaps

The automatic name conflict test checks SQLSTATE only. PostgreSQL also
suggests multirange_type_name, which Squeal does not yet implement.
Domains over multiranges, custom multirange indexes and the full range
catalog remain open. An exploratory SELECT unnest(t) FROM examples ORDER
BY 1 against a stored multirange column returned 42883. The differential
test covers expansion with a lateral FROM item. These focused checks
leave whole-file compatibility and crash safety unqualified.
