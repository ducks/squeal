# System catalog relationship audit

The PostgreSQL 18.7 schedule places oidjoins late to increase the
number of catalog objects checked. Its anonymous block obtains all
relation and column names from pg_get_catalog_foreign_keys(). It reads
catalog rows and reports dangling references. No earlier script has to
create a table, role, function or index for this block to execute.
The full schedule retains the original late position, so corruptions
introduced by earlier DDL will still fail the file.

## Independent verification

The following commands ran from the repository root in nix-shell.
The separate Squeal process used the in-progress catalog projections
from the 661 worktree. Both tests ran without test_setup.

```sh
cargo fmt --check
cargo test --bin squeal-regress
cargo build --locked --bin squeal-regress
target/debug/squeal-regress run --engine reference --reference-build .cache/core-reference --profile oidjoins --timeout-secs 900
make lint
target/debug/squeal-regress run --engine squeal --server /tmp/sq656/target/debug/squeal --reference-build .cache/core-reference --in-memory --profile oidjoins --timeout-secs 900
```

All ten runner tests and lint passed. Each engine produced 219 check
notices and matched the unchanged expected file. Both outputs had SHA256
9014abd6d824693b06f5da803e6a6c4ee374125b3f7f8ad3982e48061bde174c.
The experimental Squeal binary had SHA256
3a309413c4406cc929baf59705d98444c6f5c6405e2f1ebc8fa6c5258ea55442.
These dirty-worktree probes establish the prerequisite audit only.
They cannot establish a higher full schedule score.
