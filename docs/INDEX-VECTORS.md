# Index key metadata

pg_index now exposes indcollation and indoption. Collation OIDs come
from bootstrap attributes or the indexed column and expression types.
The flags use bit 0 for descending order and bit 1 for nulls first.
Both vectors cover key positions only. INCLUDE columns remain in indkey.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/index_attribute.py && python3 tests/catalog_oid_indexes.py && python3 tests/gist_include.py
make lint
```

All 43 attribute observations matched PostgreSQL 18.7, including the
unchanged vector bounds query from opr_sanity, mixed sort directions,
lower expressions, bootstrap keys, covering indexes and restart.
The OID index and covering GiST suites matched 15 and 20 observations.
Only index definitions supported by the existing engine are covered.
An unresolved expression descriptor can still yield a null collation
vector. The remaining parallel unnest checks are outside this slice.
