# Row assignments

Expand a parenthesized list or explicit ROW after checking target count.
Bind right-hand expressions against the original row for simultaneous
assignment, including the proposed row in conflict actions. Ordinary UPDATE
supports constant defaults and implicit NULL. Generated and sequence defaults,
subquery assignments, star expansion inside ROW and ordinary UPDATE RETURNING *
remain outside this slice.

The local identity suite still expected START WITH to fail after identity
options shipped. It now checks creation and the first inserted value against
PostgreSQL. The pinned upstream files are unchanged.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/row_assignment.py && python3 tests/conflict_explain.py && python3 tests/conflict_batch.py && python3 tests/identity_generated.py && python3 tests/restart_identity.py && make lint
```

Matched PostgreSQL 18.7 on 11 assignment, 21 plan, 35 batch conflict,
78 generation and 59 sequence restart observations. Lint passed.
