# Standalone GiST audit

Slice 809 reviewed PostgreSQL 18.7 gist.sql and gist.out. The script
creates its own permanent, temporary and unlogged relations. All values
come from literals, built-ins and generate_series. The file needs no
prior scheduled tests, external datasets or extensions. It has no
conditional skips.

Both fresh servers executed the unchanged test. Each TAP log reports
one test passed with no skip. The output contains 465 lines, including
the ordered lateral point scans, expression index rechecks and wide
numeric range comparisons.

| Engine | Run directory under evidence/runs | Raw matches | Qualified Squeal passes |
| --- | --- | --- | --- |
| PostgreSQL | 1798852987124647195-3421477-reference | 1 | 0 |
| Squeal | 1798853184438288585-3435931-squeal | 1 | 1 |

The Squeal validation used the audit change with local integration
5033e674, combining bacd5275 and slices 805 through 808. The audit
classifies the dependency independently of the engine changes. The
in-memory run covers one file of 235 and gives no durability evidence.
All eleven harness unit tests and make lint passed.

## Reproduction in nix-shell after integrating slices 805 through 808

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt
cargo test --bin squeal-regress
cargo build --bins
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine reference --profile gist
target/debug/squeal-regress run --reference-build .cache/core-reference --timeout-secs 600 --engine squeal --server target/debug/squeal --profile gist --in-memory
make lint
```
