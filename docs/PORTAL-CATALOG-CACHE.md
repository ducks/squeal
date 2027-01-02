# Portal snapshots and dynamic catalogs

A portal used to pay for every dynamic catalog cache slot even for a
constant SELECT. The expanded array pushed a 10 KB text row past the
existing 20 KB test limit. The array now lives behind a lazy allocation.
Binding charges the entire array when the query references at least one
dynamic catalog, then charges the retained relation contents. Bound
snapshots also retain the text search registry for configuration lookup.

The unchanged memory boundary test passed. New tests check a retained
sequence catalog, an empty cache on a constant query, rejection one byte
under budget, and evaluation after dropping a bound configuration.
The accounting models retained payloads. It does not measure process RSS.
Lint passed. All 519 Rust tests selected for execution and 26 Python unit tests passed.
Six Rust tests remained ignored.

Run in nix-shell from the repository root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
RUST_MIN_STACK=8388608 make test
make lint
```
