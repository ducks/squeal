# Scalar GIN indexes

Squeal implements a native subset of PostgreSQL 18.7 btree_gin 1.3.
CREATE EXTENSION installs 27 single-column operator classes in public.
The extension, operator families, classes and five strategy entries per
family have database-local identities. amvalidate checks native scalar
class definitions for unique input types and complete, distinct strategy
entries. It rejects other classes. PostgreSQL C callbacks and their
pg_amproc entries are outside this implementation.

The index stores one typed key per row, with separate null postings.
A bitmap scan evaluates a comparison once per distinct key, expands
matching posting lists and checks the predicate again on heap rows.
The scan visits all distinct keys. It does not implement PostgreSQL's
page layout or partial-match acceleration. CIDR comparisons and sorting
use network order. Appends maintain the postings, mutations rebuild
them and recovery checks the stored class and posting contents.

## Evidence

The locked release binary from milestone 558 matched zero of 30 files.
The native development build matched 28 of 30 unchanged files, including
installation. PostgreSQL independently matched all 30. The two failures
are timetz input with a GMT offset and enum GIN support including a
large generated input. This is a separate contrib suite. The core
denominator remains 235.

Run in the Nix shell with the pinned reference build available.

```sh
make -C .cache/reference/build/contrib/btree_gin SHELL=$(command -v sh) install
cargo build --bin squeal
python3 tests/scalar_gin.py
python3 tests/scalar_gin_storage.py
python3 tests/catalog_descriptions.py
python3 tests/routine_languages.py
make lint
```

The diagnostic extracts the contribution from the checksum-verified
archive, runs all files in Makefile order through pg_regress and checks
each successful output byte for byte. It records the failures in
evidence/runs. An installation failure disqualifies dependent matches.
The storage test separately checks extension rollback, index selection,
duplicate keys, nulls, updates, deletes, restart and drop. These checks
do not establish general crash safety or isolation.
