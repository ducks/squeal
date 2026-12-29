# Interval aggregates and finiteness

## Aggregate transitions (441)

SUM and AVG keep months, days and elapsed microseconds separate. Each
finite transition checks the three output bounds before AVG divides
by the finite count. Signed infinities are tracked independently. Either
sign alone dominates a finite result and a mix of signs raises SQLSTATE
22008. Null inputs are ignored. MIN and MAX use the same duration ordering
as interval predicates and return the selected original value.

Run from the Nix shell with the pinned PostgreSQL 18.7 reference.

```sh
cargo build --bin squeal
python3 tests/interval_aggregates.py
make lint
```

All 40 observations matched, including grouped and filtered aggregates,
empty inputs, mixed infinities, finite overflow and the long millenniums
literal. Strict lint passed. The next upstream mismatch in this slice was
justify_hours. No window support or restricted interval typmods were added.

## Interval normalization (442)

```sh
cargo build --bin squeal && python3 tests/interval_justify.py
make lint
```

All 72 observations matched PostgreSQL, including the upstream justification
block, schema-qualified calls, overflow diagnostics, mixed signs and nulls.
The hours operation carries whole days and the days operation carries whole
months. The combined operation uses wider intermediate fields to avoid
overflow before carrying days to months. The next upstream mismatch was
the SECOND qualifier after an interval literal.
Strict lint passed.
