# Portal snapshot boundary

The 20,000 byte scratch allowance no longer accommodated both retained
metadata and a 10,000 byte text row at e301a016. The production accounting
and limits are unchanged. Measure the empty relation first, then require
the charge to grow by exactly one row vector, a Value and the text length.
The test accepts the exact budget, rejects one byte less, and still
requires two aliases to share a single retained table.

Validation in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && RUST_MIN_STACK=8388608 make test && make lint
```

All 517 enabled server tests passed, six remained ignored, and all
14 runner and 26 Python unit tests passed. These checks cover logical
retained snapshot charges. Allocator and process memory usage are outside their scope.
