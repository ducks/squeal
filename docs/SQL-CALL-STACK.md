# Evaluate recursive SQL calls outside the scalar dispatcher

Direct recursion, mutual recursion, nested arithmetic and strict calls matched PostgreSQL in 28 observations. The unchanged infinite_recurse script also passed on a debug build with default thread stacks. The existing limits on nested expressions and total calls are unchanged.

Run `cargo build --bin squeal && python3 tests/sql_recursion.py` and
`make lint test` inside nix-shell.
