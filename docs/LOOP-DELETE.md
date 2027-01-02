# Deletion inside integer loops

An anonymous integer FOR loop can execute DELETE through the normal
mutation engine and statement checks. Simple scalar conditions can use
the integer loop variable. Protected blocks restore the prior table and
index state on a caught error. DELETE RETURNING with no destination is
an error. Cursor deletes and subqueries in loop deletes are unsupported.

The integer loop cap increases from 1,024 to 2,048 iterations with the
same maximum of 4,096 executed actions. The separate RETURNING loop
implementation retains its previous limit.

## Verification

In nix-shell using the [focused runner](BRIN-INTEGERS.md), run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/aborted_subtransactions.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup btree_index/' /tmp/brin655.sh >/tmp/btree731.sh
bash /tmp/btree731.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 33 PostgreSQL 18.7 observations. These include a
2,048-iteration indexed delete and insert loop, selective removal, caught
errors and recovery. Native limit probes reject 2,049 iterations and more
than 4,096 executed actions. In pair-fnWSa9 test_setup passed and the
1,350-iteration btree_index loop completed. The upstream btree_index
file still differs on plan choices, index options, column diagnostics,
casts, expression keys and larger series.
Lint and 512 binary tests passed with 6 tests ignored.
