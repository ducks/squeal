# Access method handler identities

The descriptor generator reads pg_am from the pinned PostgreSQL 18.7
cluster. It records each method's OID, name, handler procedure and kind
and includes the referenced procedures in the static support inventory.
The two handler pseudo-types have their own input and output routines.
Supplemental type lengths come from pg_type, including the fixed
four-byte handler results.

Squeal exposes the handler OID as a regproc field in pg_am's third
position. Handler names and signatures resolve through regproc and
regprocedure. The metadata does not enable SQL execution of the internal
handlers. The access method validation function amvalidate remains
unsupported. This slice does not qualify the whole opr_sanity script.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'python3 tests/type_metadata.py --write'
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal'
TMPDIR=/tmp nix-shell --run 'python3 tests/relation_details.py && python3 tests/type_metadata.py && python3 tests/type_sanity.py && python3 tests/type_discovery.py && python3 tests/routine_languages.py && python3 tests/reg_aliases.py'
TMPDIR=/tmp nix-shell --run 'RUST_MIN_STACK=8388608 make lint'
TMPDIR=/tmp nix-shell -I nixpkgs=/nix/store/4jnnysmn3mpb7ndi3i71zlc0qj73srkc-nixos-25.05/nixos --run 'CARGO_TARGET_DIR=target/previous RUST_MIN_STACK=8388608 make lint'
```

The 21 relation checks matched, including the three pinned pg_am
statements and a seven-row join that confirms every handler resolves.
The join also checks the output label of proargtypes[0] cast to regtype.
Casts of subscripted columns now preserve the source label. The native
server explicitly rejected a direct handler call.

Both lints and descriptor regeneration passed. The other comparisons
matched across 185 types, 304 support routines, 416 built-in procedure
language descriptors, four user routines and 66 alias observations.
`TMPDIR=/tmp nix-shell --run 'python3 tests/regtype_arrays.py && python3 tests/discovery_arrays.py'`
also passed 11 regtype and 71 discovery array checks.
