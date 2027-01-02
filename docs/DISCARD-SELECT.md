# Discarded dynamic SELECT results

Scalar PL/pgSQL functions can execute one literal SELECT before
RETURN. The parser checks the command against the bounded scalar
subset and allows direct current and assigned transaction identity
calls. Evaluation runs in the caller context. A discarded value can
assign a transaction ID or propagate an exception.

Dynamic writes, arguments from string concatenation, user-defined
calls and multiple commands remain unsupported in this form. Since
the SQL string is constant, validation occurs at function creation.

PostgreSQL 18.7 matched 14 discarded command observations per WAL
layout and 42 transaction-ID snapshot checks.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/discard_select.py
python3 tests/txid.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
Lint and 516 unit tests passed, with six ignored.
