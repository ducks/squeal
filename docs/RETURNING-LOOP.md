# INSERT tuple locations and bounded loops

Slice 669 projects ctid from ordinary INSERT RETURNING, including mixed
column lists, multiple rows and INSERT SELECT. Before publishing writes,
the projection uses the destination's actual heap allocation routine and
the stored tuple image. This accounts for fillfactor, existing holes and
the previous heap tail.

An anonymous block can declare one scalar variable and execute a bounded
LOOP containing one single-row INSERT RETURNING column INTO variable,
then EXIT WHEN followed by a Boolean expression. The expression binds
against the declared variable and is evaluated with each returned value.
The usual anonymous block staging ensures statement errors discard
earlier loop writes. Execution checks the statement deadline and limits
each loop to 1,024 iterations.

## Verification

Run inside nix-shell with the pinned PostgreSQL installation and the
[diagnostic script](BRIN-INTEGERS.md) from slice 655.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/returning_loop.py
bash /tmp/brin655.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

All 23 differential observations matched PostgreSQL under each WAL
layout. The separate nonterminating-loop test verified SQLSTATE 54000
and zero rows published. In the unchanged diagnostic on the branch
based on f4ec434f, test_setup passed. The TID fill loops and subsequent
integer range maintenance results matched. The three BRIN files still
fail on other SQL and procedural operations. This branch predates the
separate Bloom filter and date offset changes.

Lint passed. The server suite passed 503 tests with six ignored.

## Limits

RETURNING ctid currently excludes conflicts, rules, triggers and parent
partition routing. The loop requires a matching scalar type, one VALUES
row and one returned column. Multi-statement loop bodies, row variables,
temporary tables and broader PL/pgSQL semantics remain unsupported here.
