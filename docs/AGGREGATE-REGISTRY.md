# User aggregate definitions

Squeal stores declarations in the routine registry and checks the identities of transition, moving, final, combine and serialization functions on recovery. Replacing a definition retains the aggregate OID and its comment. Renaming changes lookups through regproc, pg_proc and pg_aggregate. A dependent aggregate blocks removal of its support function unless the caller requests CASCADE.

The PostgreSQL 18.7 comparison matched 20 observations on each of the append and preallocated storage layouts, including a restart. The diagnostic suites matched 50 cases. The catalog checks matched 726 builtin and seven user routine records, 732 descriptions, 74 builtin aggregate descriptors and 182 linked procedures.

Run in the Nix shell from the project root.

```sh
cargo build --bin squeal
for t in aggregate_registry aggregate_ddl aggregate_ddl_errors routine_languages catalog_descriptions aggregate_catalog; do
    python3 "tests/$t.py" || exit 1
done
make lint
```

This slice implements definition and catalog operations. The aggregate executor still supports its existing builtin set. Calling a newly declared aggregate is unsupported. The argument formatter covers the tested aggregate declarations and simple routine signatures. Complex defaults, OUT parameters and arbitrary schema search paths need more coverage.
