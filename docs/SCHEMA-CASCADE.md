# Schema cascade through scoped types

DROP SCHEMA CASCADE stages the changes on a private catalog. It removes
local views and tables before the routines and types they use. Child
partitions, indexes and generated arrays follow their owners. The notice
reports explicit objects in catalog identity order. A final validation
checks the surviving catalog before publishing any notice or change.

The focused comparison covers a schema containing ten reported objects
including a composite, domains, a sequence, a function, a view, a range
partitioned table with a child and indexes, and a LIKE clone. All 31
comparisons matched PostgreSQL 18.7 per WAL layout. This includes notice
text and order, rollback, restart, schema removal and name reuse. Separate
native guards reject a surviving table column using the schema's composite
or domain and verify that the previous data remains readable.
All nine related schema and partition suites passed together on rerun
after an initial socket timeout in the sequence test. Lint passed.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/schema_cascade.py'
TMPDIR=/tmp nix-shell --run 'for t in schema_elements schema_roles scoped_sequences scoped_composites scoped_domains multirange_schema partition_options scoped_like scoped_ctas; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp nix-shell --run 'make lint'
```

Cross-schema partition trees and dependencies that require rewriting
surviving columns remain unsupported. Standalone multirange companions
in another range's schema retain the existing guard. This comparison
checks explicitly registered types and their arrays. Automatic row types
for ordinary tables remain absent from pg_type. The work covers schema
cleanup and does not claim a new upstream pass.
