# Type discovery

## 011b114

The engine derives pg_proc input rows from registered functions. Shared
array, enum and range input functions appear once. Extension rows follow
installation, rollback and recovery. Prepared snapshots account for the
generated relation when referenced.

Run `make test-type-discovery` in the Nix shell. The test compares all 64
built-in type rows, range subtypes, input routine identities and exposed
procedure attributes with PostgreSQL 18.7. It checks enum and hstore
visibility separately. The codec suites exercise 23 additional arrays,
bit and varbit, and five more ranges across both WAL layouts. Bit strings
are bounded to 1,048,576 bits. Some bit length errors occur in a different
phase. Numeric and tsvector binary input remain unsupported, including
nested values.

The [fresh import](../evidence/milestones/011b114-type-discovery.json)
retained all 6,302 rows in 401 tables. ActiveRecord discovery and reads
passed. The [strict replay](DISCOURSE-BOOT-REPLAY.md) still exits 1 with
21 exact matches out of 25.

| Trace line | Inventory | Before | 011b114 | Capture |
| --- | --- | ---: | ---: | ---: |
| 55 | Named types | 22 | 24 | 38 |
| 102 | Ranges, enums and domains | 3 | 8 | 13 |
| 124 | Element types | 7 | 30 | 58 |
| 228 | Types joined to inputs | 0 | 69 | 1,441 |

Counts alone cannot establish equality. The capture includes database-local
identities, domains and automatically generated composite types. The
strict comparator still checks row order, bytes and command tags.
