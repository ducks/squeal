# Inference column hints

Resolve misspellings in the target scope. Conflict updates also expose the
EXCLUDED fields for hints. Bare columns use the inference list location,
while supported expression keys use their argument position. More complex
arbitrary expression keys are still outside the supported grammar.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/conflict_binding.py && python3 tests/conflict_alias.py && python3 tests/conflict_batch.py && python3 tests/insert_returning.py && make lint
```

Matched PostgreSQL 18.7 on 36 binding observations per WAL layout,
28 alias, 35 batch conflict and 18 RETURNING checks. Lint passed.
