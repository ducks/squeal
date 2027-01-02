# Partial integer directory budgets

The integer directory introduced for partial indexes reserves one
(i64, usize) group per matching incoming row. The existing staging
tests still counted only row positions and INCLUDE payloads and
failed at the prior exact budget. Both now add the directory
reservation and retain their one-byte-short failure assertions.
A separate zero-budget check covers rows skipped by both predicates.

Production accounting is unchanged. The per-row reservation remains
conservative when keys repeat.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint and 516 server tests passed with six ignored. This worktree also contained the independent pretty printing change from slice 893.
