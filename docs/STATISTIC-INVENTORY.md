# Local type inventory

The catalog relationships added in slice 661 expose the composite type
pg_statistic (10029) and its array (10028). The local protocol suite now
requires these two catalog entries in the same exact ordered comparison
as other metadata-only types. This adds no executable type support and
earns no upstream score.

The initial run at 0668bdea stopped at the local inventory assertion.
Lint passed. The corrected comparison passed with all 2,108 differential statements
and 16 catalog protocol conversations. Run in nix-shell from the root.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
make test-sql && make lint
```
