# Base type option diagnostics

Unrecognized attributes generate positioned warnings in declaration
order. Missing input or output functions fail after those warnings.
Unsupported lengths still fail explicitly. When a builtin input returns
another type, shell existence and the input contract are checked before
layout support.

In nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal
python3 tests/type_options.py && python3 tests/fixed_io.py && python3 tests/implicit_shell.py && make lint
```

Six diagnostic comparisons matched PostgreSQL 18.7, including positions,
severity, SQLSTATE and hints. Each WAL layout also matched 21 fixed-layout
observations and 12 shell checks. The upstream replay first differed at
the composite with two user-defined fields.
