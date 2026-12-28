# Reject unsupported operator overloads before comparison evaluation

The expanded grammar now rejects unsupported comparison overloads with 42883. The paired join suite checks the 10,201st row using OFFSET and rejects 100,489 candidates before returning a result.

Run `cargo build --bin squeal && python3 tests/predicate_plans.py` and
`make lint test` inside nix-shell.
