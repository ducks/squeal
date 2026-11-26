# PostgreSQL reference map

Pinned source: PostgreSQL 18.7. The official archive SHA-256 is recorded in
upstream.toml and must be verified before extraction. Source paths below are
relative to that archive, available locally through make fetch-upstream.

| Area | Source/reference |
| --- | --- |
| Regression schedule and prerequisites | src/test/regress/parallel_schedule; src/test/regress/sql/test_setup.sql |
| Test execution and database setup | src/test/regress/pg_regress.c; src/test/regress/pg_regress_main.c |
| First candidate | src/test/regress/sql/boolean.sql; src/test/regress/expected/boolean.out |
| Client transport | src/interfaces/libpq/; src/bin/psql/ |
| SQL grammar and analysis | src/backend/parser/; src/include/nodes/ |
| Types and comparisons | src/backend/utils/adt/ |
| Planning and execution | src/backend/optimizer/; src/backend/executor/ |
| Catalog definitions | src/include/catalog/ |
| Transactions and recovery | src/backend/access/transam/; src/backend/storage/ |
| Concurrency tests | src/test/isolation/ |
| Recovery tests | src/test/recovery/ |
| License and notices | COPYRIGHT |

Primary documentation:
- [Running regression tests](https://www.postgresql.org/docs/18/regress-run.html)
- [Evaluating results](https://www.postgresql.org/docs/18/regress-evaluation.html)
- [Wire protocol](https://www.postgresql.org/docs/18/protocol.html)
- [Protocol message formats](https://www.postgresql.org/docs/18/protocol-message-formats.html)
- [Source archive](https://www.postgresql.org/ftp/source/v18.7/)
- [Upstream license](https://www.postgresql.org/about/licence/)

PostgreSQL 18 documents protocol 3.2 and backward compatibility with 3.0.
Do not assume that calling the protocol "v3" resolves startup negotiation.
Test the pinned libpq startup and explicitly define supported minor versions.

Reading the implementation informs the spec; it does not commit Squeal to its
process model, on-disk format, optimizer structure or extension ABI. Any copied
implementation or fixtures require attribution and upstream notices.
