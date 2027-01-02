# Protocol coverage for local-only constraints

The legacy negative tests for NO INHERIT now compare both engines
on enforcing parent writes and accepting child writes. Unsupported
declarations retain their separate rejection checks.

The CHECK suite matched 16 statements and 52 exact protocol
conversations. Named NOT NULL matched 26 statements and 54 exact
conversations. Both compared 14 error cases, with four additional
reserved-name errors in the latter suite. Lint passed. Recovery of
the new declarations is covered in slice 1108.

Inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0,
run

```sh
cargo build --bin squeal
python3 tests/sql_differential.py --checks-only
python3 tests/sql_differential.py --named-not-null-only
make lint
```
