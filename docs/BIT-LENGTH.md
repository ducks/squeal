# Length in bits

Text and bytea lengths count eight bits per encoded byte with an int4
overflow check. Bit strings retain their logical length including a
partial final byte. Nulls propagate. The immutable expression checker
validates the argument of bit_length before accepting an index.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/bit_length.py
python3 tests/json_encoding.py
RUST_MIN_STACK=8388608 make test
make lint
```

PostgreSQL 18.7 matched 34 observations per WAL layout and 55 JSON
encoding comparisons. The checks include a constant expression index
and a partial unique index. Unique indexes directly on this expression
remain unsupported. The unit runs passed 519 server tests (six ignored),
19 runner tests and 26 Python tests.
Lint passed.
