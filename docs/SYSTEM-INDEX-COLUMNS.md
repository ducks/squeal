# System attributes in indexes

Index expressions and predicates now walk their parsed trees for
references to system attributes. Direct keys use the same names.
A plain B-tree on a transaction or command identifier reports the
earlier missing default operator class error. Quoted user names
with distinct case are unaffected.

Both WAL layouts matched 21 observations against PostgreSQL 18.7,
including expression rejection and successful reuse of the index
name. The direct operator class diagnostics are specific to B-tree
defaults.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_expression_types.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. 516 server tests passed and six were ignored.
