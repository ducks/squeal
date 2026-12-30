# Predefined role identities and pi()

The PostgreSQL 18.7 pg_authid.dat definitions supply the sixteen
predefined role OIDs. Role aliases use these names in both directions,
with ordinary session and user roles retaining their existing lookup.
This change makes no grants and adds no login behavior, membership,
automatic role privileges or pg_roles rows.

The SQL binder folds the immutable zero-argument pi() call into a
double precision literal. pg_proc and regprocedure use its catalog OID
and signature. Numeric casts use the ordinary float conversion path.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/reg_aliases.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The comparisons cover the two expressions from the core types table.
The rest of the pinned type_sanity.sql script requires separate evidence.

Both lints passed. The command
`TMPDIR=/tmp nix-shell --run 'python3 tests/type_sanity.py && python3 tests/reg_aliases.py'`
matched 79 sanity comparisons and 66 alias observations. The latter
included every predefined role, invalid inputs, the pi() procedure row,
and a stored numeric and registered role pair before and after restart.
