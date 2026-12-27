# Type discovery

## 011b115

All 38 named types now resolve. The [release replay](../evidence/milestones/011b115-scalar-discovery.json)
still reports four raw differences. Seven positions differ in the first
inventory and hstore has local OID 16385 versus 42127 in the capture.

| Trace line | Inventory | Matched by name and metadata | Captured rows |
| --- | --- | ---: | ---: |
| 55 | Named types | 38 | 38 |
| 102 | Ranges, enums and domains | 8 | 13 |
| 124 | Element types | 48 | 58 |
| 228 | Types joined to inputs | 97 | 1,441 |

The extra diagnostic groups rows by type name, retaining duplicates,
NULLs and all other projected bytes. It treats the leading OID as local
when both IDs are at least 16384. All returned rows matched under this
comparison. The raw comparison still requires exact order and OIDs.
The five missing domains are cardinal_number, character_data, sql_identifier,
time_stamp and yes_or_no. The element query lacks their arrays, arrays
of two application enums and hstore, int2vector and oidvector.

The new text codecs cover point, lseg, path, box, polygon, line, circle,
money, macaddr, cidr, time, interval, bpchar and XML, plus their arrays.
The supported subset uses default geometric float rendering, C locale
money, clock and unit-based intervals, postgres and iso_8601 interval
output, and XML content without declarations or DTDs. Values are limited
to 1 MiB. Clock input is limited to 1,024 bytes. General operators, SQL
type modifiers and binary I/O for these types remain outside this slice.

Run `make test-type-discovery` to compare 92 built-in identities, 77
geometry observations, 59 address and money observations, 39 clock
observations and 34 scalar and array observations across both WAL layouts
for the restart suite. The pinned PostgreSQL build lacks libxml. Nonempty
XML and malformed XML are checked on Squeal alone. The strict release
replay, restart counts and ActiveRecord reads use the commands in
[boot replay](DISCOURSE-BOOT-REPLAY.md).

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

## 011b116

The catalog vectors and their arrays use text input and output with a
10,000-element limit per vector. int2vector requires a space or end after
a decimal number. oidvector uses the OID scanner, including signed values,
base prefixes and adjacent tokens. Binary I/O and vector operators remain
unsupported. In the Nix shell, `python3 tests/catalog_vectors.py` matched
96 observations on each WAL layout including restart. Running
`python3 tests/type_discovery.py` verified 96 built-in type records and
their routine metadata. Both are included in `make test-type-discovery`.
