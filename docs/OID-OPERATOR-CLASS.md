# OID operator class

Register the PostgreSQL 18.7 B-tree class oid_ops (1981) in family
1989. A bootstrap index on a regproc key uses the OID class. Its indclass
vector now links to the same class as a plain OID key. The index still
reports regproc as the attribute type.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/vector_expansion.py && python3 tests/index_opclasses.py && python3 tests/index_attribute.py
make lint
```

The 19 expansion checks include positive class and family links, the
aggregate index descriptor, and all three unchanged index expansion
queries from opr_sanity.sql. These matched PostgreSQL, including the
single regproc exception. The explicit B-tree class suite and 43 index
attribute comparisons also passed. Other operator classes and generic
polymorphic coercions remain incomplete.
