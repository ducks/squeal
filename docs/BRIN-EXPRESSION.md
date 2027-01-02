# BRIN expression keys

A single zero-argument immutable SQL function in the public schema can
now provide an integer BRIN key. The binder checks its signature and
the executor evaluates the function at index construction. A constant
result, including NULL, supplies the key for every live tuple. The
catalog records an expression attribute with indkey zero, retains the
function dependency, and rechecks the binding and value on recovery.

The summary directory can be rebuilt for updates, vacuum and concurrent
reindex without losing expression metadata. Direct column probes ignore
these indexes. The optimizer does not currently fold a constant function
into a selective index lookup. Other expressions, explicit operator classes
on expression keys, and mixed expression and column keys remain unsupported.

## Verification

In nix-shell using the [focused BRIN runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_expression.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup brin/' /tmp/brin655.sh >/tmp/brin712.sh
bash /tmp/brin712.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. Both WAL layouts matched all 29 observations on PostgreSQL
18.7, including initial builds over empty and populated heaps, maintenance,
catalog metadata, recovery and DROP FUNCTION dependency errors.
In pair-pjGxt4 test_setup passed and the BRIN expression section matched
unchanged upstream SQL. The full brin file still fails on this branch,
which predates inclusion summaries and widening probes and omits the
create_index prerequisite.
The binary suite passed 512 tests with 6 ignored.
