# Updates in reserved heap space

For a heap with fillfactor below 100, slice 675 tries to allocate an
updated tuple on its original page. The tuple can consume the space
reserved by fillfactor. Replacement uses the physical page and line
pointer limits. If space runs out, the regular insertion path chooses a
new position. The heap directory tracks the last line pointer and bytes
used per closed page. Recovered directories validate that recorded
positions fit their pages, and temporary table rollback preserves
allocated slots. Earlier snapshots without this optional directory can
still be loaded.

## Verification

Inside nix-shell with pinned PostgreSQL and the
[diagnostic runner](BRIN-INTEGERS.md) from slice 655, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
sed 's/test_setup brin brin_bloom brin_multi/test_setup tid tidscan tidrangescan brin brin_bloom brin_multi/' /tmp/brin655.sh >/tmp/brin675.sh
bash /tmp/brin675.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
make test-brin
```

In unchanged pair-ezSUKN, test_setup, tid, tidscan and tidrangescan
passed. The brin_bloom maintenance result after bulk updates now matches
PostgreSQL, reducing its changed lines from ten to eight on this branch.
The three BRIN files still fail. Other differences include missing
operator classes, dynamic procedural queries, and omitted prerequisite
index creation in this focused run. This branch predates the independent
anonymous loop work.

Lint and the BRIN differential suite passed, including 24 fillfactor
observations per WAL layout. The server suite passed 504 tests with
six ignored. On the parent slice 674, make test-sql also passed 2,108
differential statements and the protocol and persistent script checks.

## Limits

The heap model does not prune dead line pointers or reuse freed slots.
A third update of the same rows and inserts after many updates showed
that PostgreSQL can recycle offsets earlier. The comparisons check exact
positions for the first two updates and after reopening, then check page
boundaries, row values and summary counts for further changes. This is
a logical allocation model with approximate width calculations. The
existing allocation behavior for fillfactor 100 is unchanged.
