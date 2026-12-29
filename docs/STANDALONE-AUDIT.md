# Independent inputs for create_misc and jsonpath

PostgreSQL 18.7 create_misc creates a_star through f_star before using them. All reads use that hierarchy or pg_class entries identified by local regclass values. Its changes supply fixtures to later tests. Those consumers retain their prerequisites. The catalog link checks exercise schema-driven overflow identities, without claiming PostgreSQL physical storage.

The jsonpath file casts literal paths and calls input-validation functions on a literal array. It requires no relation or setup script. The encoding file retains its own audit.

Run each command in the Nix shell with a clean reference manifest.

```sh
cargo build --bin squeal --bin squeal-regress
cargo test --bin squeal-regress standalone
target/debug/squeal-regress run --engine squeal --server target/debug/squeal --reference-build .cache/core-reference --in-memory --profile create_misc
target/debug/squeal-regress run --engine squeal --server target/debug/squeal --reference-build .cache/core-reference --in-memory --profile jsonpath
```

Both selection checks passed. Each file ran in its own fresh Squeal database with the original SQL and expected output. Each matched and qualified individually. These in-memory probes cover SQL compatibility only and cannot establish a full schedule total.

## Date input, extraction and calendar arithmetic

PostgreSQL 18.7 date.sql creates its own DATE_TBL. Its other queries use built-in calendar expressions, session settings, and literal input diagnostics. It changes DateStyle locally to the session and resets it. No prior schedule file supplies rows or types.

```sh
cargo build --locked --bin squeal --bin squeal-regress
cargo test --bin squeal-regress standalone
target/debug/squeal-regress run --engine squeal --server target/debug/squeal --reference-build .cache/core-reference --in-memory --profile date
```

The selection tests passed and the complete unmodified file matched and qualified on a fresh database. This does not establish support for the separate timestamp, timestamptz, interval or horology files.
