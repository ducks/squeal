# Prerequisite-aware regression reports

## In-memory SQL compatibility

At 1d7fb4f1, Squeal passed **153 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 1455](../evidence/milestones/1455-upstream-types.json) records
154 raw matches. All 153 credited outputs matched the pinned files
byte for byte with complete prerequisites. The runner excluded `collate.icu.utf8`.
The only direct failure was `create_table`. Of the 81 blocked files,
`event_trigger` timed out while connecting and its client exited with code 2.

The run gained `create_table_like`, `create_type` and `largeobject` over
milestone 1075. All 150 previous passes held.
The [type](CREATE-TYPE-AUDIT.md) and [table copying](LIKE-AUDIT.md)
scripts run independently. The [large object](LARGEOBJECT-DEPENDENCY.md)
script requires test_setup. Both engines passed all 97 standalone files.
The separate btree_gin comparison held at 28 of 30.

Lint, 519 server tests with six ignored, 19 runner tests, 26 Python unit
tests, 19 focused suites and 2,108 SQL comparisons passed.

## Index methods and dictionaries (1075)

At d67f13c5, Squeal passed **150 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 1075](../evidence/milestones/1075-upstream-index-methods.json) records
151 raw matches. All 150 credited outputs were byte-identical to the
pinned expected files and all their prerequisites passed. The extra
match, `collate.icu.utf8`, had unmet prerequisites. The two direct
failures were `create_table` and `create_type`. There were 83 blocked files.

[SP-GiST](SPGIST-AUDIT.md) supplies two indexes used by
[amutils](AMUTILS-AUDIT.md). The [text search dictionaries](TSDICTS-AUDIT.md)
script is self-contained. An [array procedure entry](UNNEST-CATALOG.md)
resolves the operator reference checked by oidjoins. The run gained
amutils, create_index_spgist, oidjoins, tsdicts over milestone 1070.

Both engines passed all 95 standalone files. The separate btree_gin
comparison held at 28 of 30, with timetz and enum still open.

Lint, 518 server tests with six ignored, 18 runner tests, 26 Python unit
tests, 34 focused suites and 2,108 SQL comparisons passed.

## Compression and tuple sorting (1070)

At a1cf6cdb, Squeal passed **146 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 1070](../evidence/milestones/1070-upstream-compression.json) records
148 raw matches. The other exact outputs (amutils, collate.icu.utf8)
have skipped checks or unmet prerequisites. The direct failures were
create_table, create_type, oidjoins. There were 86 blocked files.

[Compression](COMPRESSION-AUDIT.md), [misc](MISC-DEPENDENCY.md)
and [tuplesort](TUPLESORT-AUDIT.md) have focused comparisons and
explicit prerequisite checks. The run gained
compression, misc, tuplesort over milestone 1062.
The oidjoins check still reported an unresolved unnest procedure.
An event_trigger connection timed out. That blocked file remains unverified.
Both engines passed all 94 standalone files. The separate btree_gin
comparison held at 28 of 30, with timetz and enum still open.

Lint, 518 server tests with six ignored, 15 runner tests, 26 Python unit
tests, 57 focused suites and 2,108 SQL comparisons passed.

## Catalog checks (1062)

At f91748f3, Squeal passed **143 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 1062](../evidence/milestones/1062-upstream-catalogs.json) records
145 raw matches. The other exact outputs (amutils, collate.icu.utf8)
have skipped checks or unmet prerequisites. The direct failures were
create_table, create_type, oidjoins. There were 89 blocked files.

[TOAST index attributes](TOAST-ATTRIBUTES.md) restored type_sanity.
[Polymorphic coercion](ARRAY-COERCION.md) covers array arguments when
checking operators after index creation. The run gained
copy, insert, insert_conflict, type_sanity over milestone 1022.
The oidjoins check still reported an unresolved unnest procedure.
An event_trigger connection timed out. That blocked file remains unverified.
An event_trigger connection timed out. Its blocked result provides no evidence about that script.
Both engines passed all 93 standalone files. The separate btree_gin
comparison held at 28 of 30, with timetz and enum still open.

Lint, 517 server tests with six ignored, 14 runner tests, 26 Python unit
tests, three focused suites and 2,108 SQL comparisons passed.

## Index rebuilds (1022)

At 3eabecb5, Squeal passed **139 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 1022](../evidence/milestones/1022-upstream-index-rebuilds.json) records
144 raw matches. The remaining exact outputs
(amutils, collate.icu.utf8, copy, insert, insert_conflict) have skipped checks or unmet prerequisites.
The direct failures were type_sanity, oidjoins.
There were 94 blocked files.

The complete create_index script passed, including a
[nested DROP during a live rebuild](INDEX-EFFECTS.md).
[Eight audited files](INDEX-PREREQUISITES.md) require both test_setup
and create_index. [tsrf](TSRF-DEPENDENCY.md) uses test_setup.
The run gained brin, brin_bloom, brin_multi, btree_index, create_index, limit, opr_sanity, select, select_distinct, select_distinct_on, tablesample, tsrf over milestone 1021.
It lost oidjoins, type_sanity. Missing TOAST index attributes
caused the type_sanity mismatch. The oidjoins check reported a missing
pg_proc reference for an operator using unnest. The earlier opr_sanity and tablesample
failures are resolved. Both engines passed all 93 standalone files.
The separate btree_gin comparison held at 28 of 30, with timetz and
enum still open.

The combined build passed lint, 517 server tests with six ignored,
14 runner tests, 26 Python unit tests, 47 changed scripts and 2,108
SQL comparisons. A fresh replay running opr_sanity after create_index
also identified a polymorphic array coercion gap outside schedule order.

## Prepared plans (1021)

At 9cedb03e, Squeal passed **129 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 1021](../evidence/milestones/1021-upstream-plancache.json)
gained [plancache](PLANCACHE-DEPENDENCY.md). The temporary view
[borrows the identities of indexes](VIEW-INPUT-INDEXES.md) on
shared tables. This intermediate run lost opr_sanity and tablesample. The failed opr_sanity prerequisite also blocked copy, insert and insert_conflict despite matching outputs.
Index plan changes also broke the raw matches for brin and brin_multi.
One ordered range unit failed, with 515 passing and six ignored. The
corrections are tracked separately in [967](RETAIN-ORDERED-BOUNDS.md),
[971](BRIN-CROSS-INTEGER.md), [950](SAMPLED-LEAVES.md) and
[1006](OID-JOIN.md). At 17d124f4 the range and BRIN fixes passed all
516 enabled server tests, 12 runner tests and 26 Python unit tests.
Three fresh runs matched test_setup, insert and
insert_conflict. The remaining direct failures were
opr_sanity, tablesample.

The 140 raw matches include files with skipped checks
or unmet dependencies (amutils, brin_bloom, btree_index, collate.icu.utf8, copy, insert, insert_conflict, limit, select, select_distinct, select_distinct_on). There were 104
blocked files. Both engines passed 93 standalone files independently.
Squeal passed test_setup alone. The separate btree_gin contrib run
matched 28 of 30 files. The timetz and enum cases still differ.

| Changed lines | Milestone 839 | Milestone 1021 |
| --- | ---: | ---: |
| opr_sanity | 0 | 21 |
| oidjoins | 0 | 0 |
| drop_if_exists | 0 | 0 |
| brin | 0 | 24 |
| brin_bloom | 0 | 0 |
| brin_multi | 0 | 24 |
| stats_import | 0 | 0 |
| copy | 0 | 0 |
| gin | 0 | 0 |
| gist | 0 | 0 |
| plancache | 123 | 0 |
| select | 206 | 0 |
| limit | 376 | 0 |
| btree_index | 0 | 0 |
| amutils | 0 | 0 |
| select_distinct | 0 | 0 |
| create_index | 1111 | 319 |
| create_procedure | 0 | 0 |
| insert | 0 | 0 |
| insert_conflict | 0 | 0 |
| create_operator | 0 | 0 |
| replica_identity | 0 | 0 |
| tablesample | 0 | 10 |

Line counts are diagnostic. Only whole files with satisfied prerequisites
count toward the total.

## Conflict and GiST checks (839)

At 6df36123, Squeal passed **133 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 839](../evidence/milestones/839-upstream-conflicts.json)
adds [GiST](GIST-AUDIT.md) and insert_conflict. Conflict updates now
support [correlated EXISTS](CONFLICT-EXISTS.md) and its [plan
output](CONFLICT-EXISTS-PLAN.md). Three fresh runs matched test_setup,
insert and insert_conflict. The remaining direct failures were
create_table and create_type.

The 141 raw matches include files with skipped checks
or unmet dependencies (amutils, brin, brin_bloom, brin_multi, btree_index, collate.icu.utf8, select_distinct, select_distinct_on). There were 100
blocked files. Both engines passed 93 standalone files independently.
Squeal passed test_setup alone. The separate btree_gin contrib run
matched 28 of 30 files. The timetz and enum cases still differ.

| Changed lines | Milestone 817 | Milestone 839 |
| --- | ---: | ---: |
| opr_sanity | 0 | 0 |
| oidjoins | 0 | 0 |
| drop_if_exists | 0 | 0 |
| brin | 0 | 0 |
| brin_bloom | 0 | 0 |
| brin_multi | 0 | 0 |
| stats_import | 0 | 0 |
| copy | 0 | 0 |
| gin | 0 | 0 |
| gist | 120 | 0 |
| btree_index | 4 | 0 |
| amutils | 0 | 0 |
| select_distinct | 0 | 0 |
| create_index | 1236 | 1111 |
| create_procedure | 0 | 0 |
| insert | 0 | 0 |
| insert_conflict | 203 | 0 |
| create_operator | 0 | 0 |
| replica_identity | 0 | 0 |
| create_table | 707 | 705 |
| create_type | 261 | 261 |

Line counts are diagnostic. Only whole files with satisfied prerequisites
count toward the total.

## Index and catalog checks (817)

At bacd5275, Squeal passed **131 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 817](../evidence/milestones/817-upstream-indexes.json)
restores opr_sanity and copy and adds insert and gin. The
[catalog refresh](PROCEDURE-DESCRIPTIONS.md) supplied missing procedure
comments. The [GIN audit](GIN-AUDIT.md) verified its independent setup.
Three fresh runs matched insert after test_setup. The remaining direct
failure was insert_conflict.

The 138 raw matches include files with skipped checks
or unmet dependencies (amutils, brin, brin_bloom, brin_multi, collate.icu.utf8, select_distinct, select_distinct_on). There were 103
blocked files. Both engines passed 92 standalone files independently.
Squeal passed test_setup alone. The separate btree_gin contrib run
matched 28 of 30 files. The timetz and enum cases still differ.

| Changed lines | Milestone 766 | Milestone 817 |
| --- | ---: | ---: |
| opr_sanity | 9 | 0 |
| oidjoins | 0 | 0 |
| drop_if_exists | 0 | 0 |
| brin | 0 | 0 |
| brin_bloom | 0 | 0 |
| brin_multi | 0 | 0 |
| stats_import | 0 | 0 |
| copy | 0 | 0 |
| gin | 20 | 0 |
| btree_index | 247 | 4 |
| amutils | 0 | 0 |
| select_distinct | 21 | 0 |
| create_index | 1463 | 1236 |
| create_procedure | 0 | 0 |
| insert | 0 | 0 |
| insert_conflict | 465 | 203 |
| create_operator | 0 | 0 |
| replica_identity | 0 | 0 |

Line counts are diagnostic. Only whole files with satisfied prerequisites
count toward the total.

## Insert and procedure checks (766)

At 9b429d05, Squeal passed **127 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 766](../evidence/milestones/766-upstream-inserts.json)
adds create_procedure. The opr_sanity check regressed because
three index property functions lacked descriptions in pg_description.
Both copy and insert matched the expected output but remained blocked.
The [procedure dependency audit](PROCEDURE-DEPENDENCY.md) verifies
the int8_tbl prerequisite. Three fresh runs also matched insert after
test_setup. The sole direct failure was opr_sanity. The insert_conflict script still differs.

The 135 raw matches include these files with skipped checks
or unmet dependencies (amutils, brin, brin_bloom, brin_multi, collate.icu.utf8, copy, insert, select_distinct_on).
There were 107 blocked files. Both engines passed 91 standalone files
independently and Squeal passed test_setup alone. The separate btree_gin
contrib run matched 28 of 30 files. The timetz and enum cases still differ.

| Changed lines | Milestone 737 | Milestone 766 |
| --- | ---: | ---: |
| oidjoins | 0 | 0 |
| drop_if_exists | 0 | 0 |
| brin | 52 | 0 |
| brin_bloom | 0 | 0 |
| brin_multi | 306 | 0 |
| stats_import | 0 | 0 |
| copy | 0 | 0 |
| gin | 231 | 20 |
| btree_index | 260 | 247 |
| amutils | 176 | 0 |
| select_distinct | 107 | 21 |
| create_index | 2040 | 1463 |
| create_procedure | 11 | 0 |
| insert | 120 | 0 |
| insert_conflict | 521 | 465 |
| create_operator | 0 | 0 |
| replica_identity | 0 | 0 |
| opr_sanity | 0 | 9 |

Line counts measure differences for diagnosis. The score includes only
whole files with satisfied prerequisites.

## Recovery after catalog checks (737)

At 385efda4, Squeal passed **128 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 737](../evidence/milestones/737-upstream-recovery.json)
recovers create_operator and replica_identity and adds oidjoins, with
all 125 prior passes retained. The [anonymous block change](DYNAMIC-INFO.md)
preserves INFO severity. The [CHECK fix](CHECK-FUNCTION.md) resolves
catalog references to columns inside function calls after BRIN setup.

The full schedule produced 131 raw matches. The ICU test skipped its
checks. Both brin_bloom and select_distinct_on still require create_index.
The two direct failures were insert and insert_conflict. Another 105
files remained blocked. Both engines independently passed all 91 standalone files,
and Squeal passed test_setup alone. The separate btree_gin run matched
28 of 30 contrib files.

| Changed lines | Milestone 701 | Milestone 737 |
| --- | ---: | ---: |
| oidjoins | 182 | 0 |
| drop_if_exists | 0 | 0 |
| brin | 211 | 52 |
| brin_bloom | 1 | 0 |
| brin_multi | 245 | 306 |
| stats_import | 0 | 0 |
| copy | 0 | 0 |
| select_distinct | 142 | 107 |
| create_index | 2140 | 2040 |
| create_procedure | 360 | 11 |
| insert | 215 | 120 |
| insert_conflict | 521 | 521 |
| create_operator | 4 | 0 |
| replica_identity | 142 | 0 |

These line counts track incomplete files. Only complete files with
satisfied prerequisites count toward the total.

## Conditional drops and catalog regressions (701)

At a0888cd9, Squeal passed **125 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 701](../evidence/milestones/701-upstream-drops.json)
adds drop_if_exists but loses create_operator and replica_identity.
The complete schedule checks the catalog references after user DDL.
The [runtime catalog fix](RUNTIME-CATALOG-LINKS.md) removed all six
foreign key warnings. An unsupported CHECK expression still blocked oidjoins. The [conditional DROP audit](DROP-AUDIT.md)
also verified the script on fresh databases.

Both engines independently matched all 91 standalone files. Squeal
passed test_setup on its own. The full schedule had 127 raw matches,
with collate.icu.utf8 skipped and select_distinct_on blocked by
create_index. There were 5 direct failures and
105 blocked files. The separate btree_gin run
matched 28 of 30 contrib files.

| Changed lines | Milestone 673 | Milestone 701 |
| --- | ---: | ---: |
| oidjoins | 6 | 182 |
| drop_if_exists | 105 | 0 |
| brin | 95 | 211 |
| brin_bloom | 8 | 1 |
| brin_multi | 162 | 245 |
| stats_import | 0 | 0 |
| copy | 0 | 0 |
| insert | 338 | 215 |
| insert_conflict | 523 | 521 |
| create_operator | 0 | 4 |
| replica_identity | 0 | 142 |

Only whole files with satisfied prerequisites count. The local unit
suite caught a memory budget failure in a portal snapshot on this
revision. Slice 715 addresses it separately,
without changing the upstream results.

## Catalog checks after DDL (673)

At 0668bdea, Squeal retained **126 of 235** unchanged PostgreSQL 18.7
files in memory. [Milestone 673](../evidence/milestones/673-upstream-catalog.json)
records the release build, commands, hashes and every qualified file.
Of 128 raw matches, collate.icu.utf8 skipped its checks and select_distinct_on
still depends on create_index. Three files failed directly and 106 were
blocked. The separate btree_gin run retained 28 of 30 contrib passes.

Both engines passed all 90 standalone files independently. Squeal passed
test_setup alone. The full schedule exposed six dangling references in
oidjoins after earlier DDL, despite the clean standalone result. Three
shell types referenced procedure 2306 and three operators referenced
factorial. The largeobject script lost its connection on an unsupported
frontend message. The server continued the rest of the schedule.

| Changed lines | Milestone 649 | Milestone 673 |
| --- | ---: | ---: |
| oidjoins | 220 | 6 |
| drop_if_exists | 414 | 105 |
| brin | 143 | 95 |
| brin_bloom | 117 | 8 |
| brin_multi | 254 | 162 |
| insert | 863 | 338 |
| insert_conflict | 521 | 523 |

The two additional insert_conflict lines remain a regression to investigate.
These differences are diagnostic only. The local type inventory needed
[an update](STATISTIC-INVENTORY.md) before the SQL suite passed.

## Heap storage (649)

At 61aeaad9, Squeal passed **126 of 235** unchanged PostgreSQL 18.7
files in memory. All 126 files from [milestone 647](../evidence/milestones/647-insert-integration.json)
still pass, including [COPY](COPY-PROGRESS.md). Reaching 202 requires
76 more files.

The release run returned pg_regress exit 1 with 107 output mismatches.
Of the 128 raw matches, collate.icu.utf8 skipped its checks and
select_distinct_on depends on a failed create_index. Two files failed
directly and 107 were blocked. Both engines independently passed all
89 standalone files. Squeal passed setup alone. The separate
[btree_gin suite](SCALAR-GIN.md) retained 28 of 30 unchanged contrib passes.

The table counts added and removed lines in each diff. Only complete
files with satisfied prerequisites count toward the score.

| File | Milestone 647 | [Milestone 649](../evidence/milestones/649-plain-heap.json) |
| --- | ---: | ---: |
| stats_import | 0 | 0 |
| copy | 0 | 0 |
| insert | 902 | 863 |
| insert_conflict | 521 | 521 |

Three fresh runs of test_setup, insert and insert_conflict reproduced
the full schedule output hashes for both INSERT files. Neither file
passes yet. The [scalar subquery](INSERT-SUBQUERY.md) and
[large tuple](PLAIN-HEAP.md) sections now match. The first remaining
insert difference is a composite type with an array field. The first
insert_conflict differences involve unique index operator classes
and explicit collations.

Integrated checks passed with 512 Rust tests, six ignored Rust tests,
26 Python unit tests, 2,108 SQL comparisons and 205 storage tests.

Even a score of 235/235 would establish only the behavior exercised by
this schedule and configuration. For example, two writers can pass
single-session SQL tests and still encounter different blocking behavior
under Squeal's [serialized transactions](TRANSACTIONS.md). Concurrency,
[storage recovery](STORAGE.md), extensions and [performance](POSTGRES-BENCHMARK.md)
each need independent evidence.

The [recorded evidence](../evidence/milestones/649-plain-heap.json) includes the commands, complete pass lists,
source pin, revision and checksums. In-memory runs establish no crash recovery,
durability, isolation or operational readiness.

Run these commands from the repository root in the Nix shell after preparing
the pinned reference build. The last command returns nonzero for a partial pass.

```sh
cargo build --release --locked --bin squeal --bin squeal-regress
target/release/squeal-regress run --engine reference --reference-build .cache/core-reference --profile standalone --timeout-secs 900
target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile standalone --timeout-secs 900
target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile test_setup --timeout-secs 900
target/release/squeal-regress run --engine squeal --server target/release/squeal --reference-build .cache/core-reference --in-memory --profile core-diagnostic --timeout-secs 3600
```

## Catalog checks (558)

The opr_sanity diff changed from 844 to 697 added and removed
lines against the pinned output, measured with `diff -U0`. The file
still fails. The other four direct failures have unchanged difference counts.

The [pseudo-type inventory](PSEUDO-TYPES.md) covers input and output
links. [Procedure costs](PROCEDURE-COSTS.md) expose planner metadata
without implementing the planner callbacks. [Builtin descriptions](CATALOG-DESCRIPTIONS.md)
come from the pinned catalog and are available locally.
[Vector expansion](VECTOR-EXPANSION.md) pairs elements by position
before [joining derived rows](DERIVED-JOIN-PROBES.md) with attribute
and [OID operator class](OID-OPERATOR-CLASS.md) metadata.

The complete schedule also exercised [range coercibility](RANGE-COERCIBILITY.md)
that the isolated index run missed. The [inventory checks](PSEUDO-INVENTORY.md)
now compare pseudo-types in both text and binary formats.

Five added ERROR lines remain in opr_sanity, down from 18. One involves
a correlated ARRAY expression. Two NOT EXISTS queries refer to outer
columns inside binary_coercible. The others require amvalidate and a
btequalimage procedure reference. The largest remaining differences are
the lists of leakproof routines and operator family strategies. Removing
the five errors alone would still leave missing rows.

Run the release commands above and these checks in the Nix shell

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
cargo build --bin squeal
for t in type_metadata type_sanity routine_languages catalog_descriptions \
    extension_comments relation_comments init_privs correlated_exists \
    vector_expansion multirange_unnest lateral_input_info comma_joins \
    index_opclasses index_attribute; do
    python3 "tests/$t.py" || exit 1
done
```

The combined checks cover 203 types, 324 support routines, 706 built-in
procedures and 712 descriptions. All three unchanged index expansion
queries matched. Strict lint passed on Rust 1.86 and 1.99.1. The test
runs passed 490 Rust tests with six ignored, 26 Python tests, 2,108 SQL
differential statements and 205 storage tests.

## Catalog metadata (549)

The difference in opr_sanity fell from 980 to 844 added and
removed lines against the pinned output, measured with `diff -U0`.
The file still fails. The other four direct failures have unchanged
difference counts.

[Conversion metadata](CONVERSION-CATALOG.md) links 128 conversions to
84 procedures. The [procedure fields](PROCEDURE-FIELDS.md) include
module paths for those C procedures, argument names and output modes.
SQL bodies use source text in place of PostgreSQL's internal node format.
[Subquery membership](CATALOG-MEMBERSHIP.md) can compare registered
object references to OIDs. The [aggregate catalog](AGGREGATE-SYSTEM-COLUMNS.md)
has local tuple identities. [Array bounds](ARRAY-BOUNDS.md) now cover
zero-based vectors, including [index collations and options](INDEX-VECTORS.md).

The number of added ERROR lines in opr_sanity fell from 40 to 18.
Missing pg_proc fields include procost, prosupport and tableoid.
The remaining failures also involve pseudo-types, catalog descriptions,
array expansion, correlated queries and access method validation.
Not all non-ASCII character conversions are executable.

The initial run exposed an obsolete [procedure privilege mapping](PROCEDURE-GRANTS.md)
and an unregistered [conversion OID index](CONVERSION-INDEX.md). The
recorded runs include both fixes.

Repeat the release commands above and run the focused checks in the Nix shell

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
cargo build --bin squeal
for t in init_privs conversion_catalog routine_languages regress_module correlated_exists \
    in_subqueries aggregate_catalog catalog_vectors publication_catalogs \
    builtin_signatures index_attribute catalog_oid_indexes gist_include; do
    python3 "tests/$t.py" || exit 1
done
```

The integrated procedure comparison matched 686 built-ins and seven
user routines across restart. Both Rust 1.86 and 1.99.1 passed strict
lint. Validation included 490 Rust tests with six ignored, 26 Python
tests, 2,108 SQL differential statements and 205 storage tests.

## Catalogs and joins (540)

The opr_sanity output difference fell from 1,264 to 980 added and
removed lines, measured with `diff -U0` against the pinned expected file.
The file still fails. This change adds [aggregate metadata](AGGREGATE-CATALOG.md)
for 74 signatures, [operator kinds](OPERATOR-KINDS.md) and
[seven access method handlers](ACCESS-METHOD-HANDLERS.md). The catalogs
cover a subset of built-ins. Registering a procedure does not implement
its execution.

[Text joins](TEXT-JOIN-PROBES.md) and [multi-table joins](BOUNDED-JOIN-ORDER.md)
reduce intermediate row counts while preserving the existing limits.

The same diff showed 89 added ERROR lines before these changes and 40
afterward. All 14 cross join limit errors cleared. The remaining errors
include missing pg_conversion, pg_proc fields, catalog ctid and subquery
membership support. The other four direct failures were unchanged.

Repeat the release commands above. For focused validation in the Nix shell run

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
cargo build --bin squeal
for t in aggregate_catalog operator_kinds relation_details comma_joins \
    cross_join grouped_joins mixed_joins type_metadata type_sanity \
    routine_languages reg_aliases; do
    python3 "tests/$t.py" || exit 1
done
```

The initial Rust run exposed a stale count of six pseudo-types. The
test now checks eight and verifies both new handler identities. This
test-only change followed the release build. Strict lint passed on Rust
1.86 and 1.99.1. The rerun passed 490 Rust tests with six ignored and
26 Python tests. All 2,108 differential SQL statements matched PostgreSQL.
The storage suite passed 205 tests.

## User-defined comparisons (534)

The unchanged expressions file matched byte for byte. Its last transaction
[stores an integer-backed base type](BASE-INT-STORAGE.md), defines
[comparison functions](BASE-COMPARISONS.md) and [linked equality
operators](BASE-OPERATORS.md), and registers a [default hash operator
class](BASE-HASH-CLASS.md). Replacing the comparison routine changes the
result of [IN and NOT IN](BASE-MEMBERSHIP.md) on null operands. Both short
and long lists use a linear scan. Hashed membership and physical hash
indexes on user base types remain open.

The [catalog vector checks](CATALOG-VECTOR-LENGTHS.md) cover argument
counts and conversion to regtype arrays. The [routine catalog](ROUTINE-LANGUAGES.md)
reports language and variadic type OIDs for the registered functions.
The focused comparison covered 407 built-ins and four user functions.
Variadic function declarations are still unsupported.

Each count sums added and removed output lines, excluding diff headers.

| File | 526 | 534 | Result or remaining gap |
| --- | ---: | ---: | --- |
| expressions | 112 | 0 | Exact match |
| stats_import | 1,091 | 1,091 | Restoring relation and attribute statistics |
| tstypes | 1,122 | 1,122 | Nested tsquery operations and ranking |
| opr_sanity | 1,282 | 1,264 | Aggregate and procedure catalogs |
| horology | 2,461 | 2,461 | Date and timestamp input templates |
| geometry | 4,440 | 4,440 | Geometric arithmetic and operators |

Repeat the earlier focused suites and run the following in the Nix shell.

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
cargo build --bin squeal
for t in base_operators base_comparisons base_hash_class base_int_storage \
    catalog_vectors vector_comparisons create_cast create_operator operator_links \
    hash_opclasses hash_functions routine_languages; do
    python3 "tests/$t.py" || exit 1
done
```

Strict lint passed on Rust 1.86 and 1.99.1. Validation included 490 Rust
tests (six ignored), 26 Python unit tests, 2,108 differential SQL statements
and 205 storage tests.

## Type catalogs (526)

The unchanged type_sanity output matched byte for byte. Its checks
exercise [array and composite identities](TYPE-ARRAY-METADATA.md),
[attribute layouts](ATTRIBUTE-LAYOUT.md), [computed EXISTS keys](CORRELATED-EXISTS.md)
and [three-table joins](JOIN-RESIDUAL.md). A combined test caught an
[incorrect column count for composites](COMPOSITE-LAYOUT.md).

Creating and inspecting the core types table also exercised
[transaction time](TIME-NOW.md), [predefined role lookup and pi](CORE-ROLE-PI.md),
[ACL input](ACLITEM-INPUT.md), [ACL descriptors](ACLITEM-CATALOG.md),
[temporal multiranges](TEMPORAL-MULTIRANGE-STORAGE.md) and
[regtype arrays](REGTYPE-ARRAYS.md). Catalog discovery compared 183 type
identities. Some entries supply only metadata. The [expression plans](EXPRESSION-PLANS.md)
cover two view descriptions and four plans. The rest of expressions
still needs custom operator support.
The regtype array cast now succeeds in opr_sanity. The next error comes
from array_length on an oidvector. Its diagnostic adds two
lines. The [ACL inventory assertion](ACLITEM-INVENTORY.md) was corrected
after the release build. This test-only change left the server unchanged.

Each count sums added and removed output lines, excluding diff headers.

| File | 512 | 526 | Result or remaining gap |
| --- | ---: | ---: | --- |
| type_sanity | 94 | 0 | Exact match |
| expressions | 189 | 112 | Custom base type, operators and hash operator class |
| stats_import | 1,091 | 1,091 | Restoring relation and attribute statistics |
| tstypes | 1,122 | 1,122 | Nested tsquery operations and ranking |
| opr_sanity | 1,280 | 1,282 | Aggregate and procedure catalogs |
| horology | 2,461 | 2,461 | Date and timestamp input templates |
| geometry | 4,440 | 4,440 | Geometric arithmetic and operators |

Repeat the earlier focused suites and run the following in the Nix shell.

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-sql
make test-storage
cargo build --bin squeal
for t in reg_aliases correlated_exists comma_joins regtype_arrays aclitem_input \
    attribute_layout time_now expression_plans type_discovery collation_catalog \
    catalog_acl_arrays type_metadata type_sanity multirange_storage range_aggregates; do
    python3 "tests/$t.py" || exit 1
done
```

Strict lint passed on Rust 1.86 and 1.99.1. Validation included 490 Rust
tests (six ignored), 26 Python unit tests, 2,108 differential SQL statements
and 205 storage tests.

## Encoding and regular expressions (511)

The encoding and regex files matched byte for byte. The encoding run uses
the configured regression module to expose Rust implementations of the
[raw datum](RAW-TEXT.md) and [wide character](WIDE-CHARACTERS.md) probes.
The [procedural routine](SCALAR-BLOCKS.md) evaluated all 56 input rows and
reported the conversion results. The final error cases exercise
[Unicode diagnostics](UNICODE-DIAGNOSTICS.md).

The [regex matcher](REGEX-COMPAT.md) handles lookaround and repeated
captures with bounded work. [Prefix scans](REGEX-PLANS.md) use the leading
name key on the generated procedure catalog and recheck the full pattern.
The new capabilities cover a subset of PostgreSQL regular expressions,
procedural syntax and catalog metadata.

Seven files still fail directly. Counts below sum added and removed
lines without diff headers. These counts do not measure whole-file
passes or the effort needed to resolve a failure.

| File | 502 | 512 | Remaining gaps |
| --- | ---: | ---: | --- |
| type_sanity | 382 | 94 | Correlated catalog queries, attribute fields, regtype arrays |
| expressions | 304 | 189 | Numeric view descriptions, plans and custom operators |
| stats_import | 1,088 | 1,091 | Restoring relation and attribute statistics |
| tstypes | 1,122 | 1,122 | Nested tsquery operations and ranking |
| opr_sanity | 1,272 | 1,280 | pg_aggregate and pg_proc columns |
| horology | 2,482 | 2,461 | Date and timestamp input templates |
| geometry | 4,440 | 4,440 | Geometric arithmetic and operators |

The [catalog work](TYPE-SANITY.md) links 141 types to 288 supporting
routines. [Clock and schema expressions](EXPRESSION-COMPAT.md) cover
the first 19 statements of expressions.sql. Column suggestions added
three lines to stats_import. The opr_sanity output changed with the
new hints, qualified names and type metadata.

Repeat the checks from milestone 502 and these checks in the Nix shell.

```sh
cargo build --bin squeal
for t in raw_text wide_characters scalar_blocks regress_module regex_compat \
    expression_compat type_metadata type_sanity unicode_diagnostics; do
    python3 "tests/$t.py" || exit 1
done
```

Strict lint passed on Rust 1.86 and 1.99.1. Validation included 490 Rust
tests (six ignored), 26 Python unit tests, 2,108 differential SQL statements
and 205 storage tests. The unit suite includes the [regproc inventory
correction](TYPE-SANITY.md#procedure-lookup-511) after the release build.

## Strings (501)

The unchanged strings file matched byte for byte, closing all 650 changed
lines from milestone 495. The changes cover [LIKE and ESCAPE](LIKE-ESCAPE.md),
[Unicode and padding](STRING-CHARS.md), [binary functions](BYTE-FUNCTIONS.md),
[integer conversions](INTEGER-RADIX.md) and
[external heap allocation](EXTERNAL-STORAGE.md). The heap tracks overflow
pages and tuple placement while retaining logical values in native storage.
Some constant errors can still send field metadata earlier than PostgreSQL.

Nine files previously blocked on strings now have all recorded prerequisites.
The counts below sum added and removed output lines without diff headers.
One error can affect many lines, so these counts do not measure effort.

| File | Changed lines | Observed gaps |
| --- | ---: | --- |
| encoding | 214 | Regression module signatures and bytea to text conversions |
| expressions | 304 | Function-style date conversion and custom type myint |
| type_sanity | 382 | Type catalog columns including typoutput and typreceive |
| regex | 557 | Regular expression syntax and scan plans |
| stats_import | 1,088 | Restoring relation and attribute statistics |
| tstypes | 1,122 | Nested tsquery operations and ranking overloads |
| opr_sanity | 1,272 | pg_aggregate and pg_proc columns |
| horology | 2,482 | Date and timestamp input templates |
| geometry | 4,440 | Geometric arithmetic and operators |

Repeat the checks from milestone 495 and run these comparisons in the Nix shell.

```sh
cargo build --bin squeal
for t in integer_radix external_storage toast_catalog text_like string_chars byte_functions; do
    python3 "tests/$t.py" || exit 1
done
```

Both Rust 1.86 and 1.99.1 passed strict lint. The combined checks passed
490 Rust tests (six ignored), 26 Python unit tests, 205 storage tests,
2,108 SQL comparisons and the focused checks above. The unit run includes
the [inventory assertion correction](INTEGER-RADIX.md#inventory-check-501)
after the release build. That change touches test expectations only.

## Zoned timestamps and strings (495)

The unchanged timestamptz file matched byte for byte, closing all 338
added and removed output lines from milestone 488. The combined run covers
[local-time views and filters](AT-LOCAL.md), [constructors](ZONED-CONSTRUCTOR.md),
[calendar arithmetic and series](ZONED-SERIES.md), and
[symbolic age and Unix conversion](ZONED-AGE-EPOCH.md).
Squeal can still send field metadata before a constant error that PostgreSQL
raises during planning.

[Overlay and escape encoding](STRING-OVERLAY.md) and
[substring positions and delimited fields](SPLIT-PART.md) reduced strings
from 846 to 650 changed output lines. The first difference is bytea LIKE.
Horology remains blocked on strings. Its first mismatch involves compact
zoned input such as `20011227 040506+08`. Its diff grew from 2,258 to
2,482 lines because 112 unsupported two-argument to_timestamp calls now
report the unsupported signature with a source line and caret. These
queries still need date and time template parsing.

Repeat the checks from milestone 488 and run these comparisons in the Nix shell.

```sh
cargo build --bin squeal
for t in zoned_age_epoch zoned_constructor zoned_series at_local string_overlay split_part; do
    python3 "tests/$t.py" || exit 1
done
```

Both Rust 1.86 and 1.99.1 passed strict lint. The merged revision passed
490 Rust tests (six ignored), 26 Python unit tests, 205 storage tests,
2,108 SQL comparisons and all 473 focused comparisons above.

## Multiranges (488)

The unchanged multirangetypes output matched byte for byte, closing the
64 lines of differences at milestone 479. The full schedule includes
rangetypes, which creates the array and bit string ranges needed later.
The [catalog integration](COMPANION-CATALOG.md) check also runs the real
psql client before and after revoking public usage.

The changes cover [schema permissions](MULTIRANGE-SCHEMA.md),
[ownership](MULTIRANGE-OWNER.md), [custom subtypes](MULTIRANGE-SUBTYPES.md),
[wide numeric bounds](NUMERIC-MULTIRANGE-BOUNDS.md) and
[custom multirange arrays](CUSTOM-MULTIRANGE-ARRAYS.md). Type discovery
uses [catalog visibility](TYPE-VISIBILITY.md) and
[correlated scalar filters](CORRELATED-WHERE.md).

The next direct mismatches are text OVERLAY in strings and
make_timestamptz in the session zone. Whole-file matches do not cover
all protocol phases. In particular, some invalid bounds and denied type
lookups send column metadata earlier than PostgreSQL.

Repeat the checks from milestone 479 and these checks in the Nix shell.

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-storage
make test-sql
python3 tests/multirange_owner.py --arrays
for t in builtin_signatures type_ownership correlated_scalars correlated_arrays \
    multirange_owner multirange_schema multirange_subtypes type_visibility \
    custom_multirange_arrays numeric_multirange_bounds correlated_where companion_catalog; do
    python3 "tests/$t.py" || exit 1
done
```

Both Rust 1.86 and 1.99.1 passed strict lint. The merged revision passed
490 Rust tests (six ignored), 26 Python unit tests, 205 storage tests,
2,108 SQL comparisons and the focused checks above.

## Progress on the three direct failures (479)

The same three files failed directly. Across those files the number of
added and removed output lines fell from 3,221 to 1,248. These counts
exclude diff headers. One failure can change many lines of output.

| File | Lines at 468 | Lines at 479 | First remaining difference |
| --- | ---: | ---: | --- |
| strings | 1189 | 846 | OVERLAY on text |
| timestamptz | 1764 | 338 | make_timestamptz in the session zone |
| multirangetypes | 268 | 64 | ALTER TYPE ownership of a range and its multirange |

The strings comparison now includes [capture and split functions](REGEXP-MATCHES.md)
and [binary POSITION](BYTEA-POSITION.md). The largest reduction came from
[local timestamp fields](ZONED-PARTS.md) and [zoned formatting](ZONED-FORMAT.md).

Multirange checks cover [domains](MULTIRANGE-DOMAINS.md),
[explicit names](MULTIRANGE-NAMES.md), [routine type inference](MULTIRANGE-POLYMORPHISM.md)
and [integer and numeric arrays](MULTIRANGE-ARRAYS.md).
One invalid range expression sends column metadata before its error,
where PostgreSQL sends only the error. Ownership, schema changes, arrays of
custom multiranges and large numeric bounds remain open.

Repeat the checks from milestone 468 with the following additional tests.
The routines target includes multirange polymorphism.

```sh
for t in multirange_arrays range_aggregates zoned_parts zoned_format \
    multirange_names multirange_domains regexp_matches bytea_position; do
    python3 "tests/$t.py" || exit 1
done
make test-routines
```


Strict lint passed with Rust 1.86 and 1.99.1. The integrated checks
passed 490 Rust tests (six ignored), 26 Python unit tests, 205 storage
tests and 2,108 SQL comparisons. Run the following from the Nix shell.

```sh
make lint
RUST_MIN_STACK=8388608 make test
make test-storage
make test-sql
```

The initial parallel run exposed stale registry counts and insufficient
hstore cache accounting, fixed in [slice 478](MULTIRANGE-ARRAYS.md).
Two view publication fault checks and a PostgreSQL reference query
timed out during concurrent builds. Storage and SQL passed in sequence
with the original timeouts.

## Interval and related expressions (468)

The unmodified interval file passed in the complete schedule. It exercises
[arithmetic and truncation](INTERVAL-CLOCK.md), [CROSS JOIN](CROSS-JOIN.md)
and a [PL/pgSQL function](DYNAMIC-SCALAR.md) that returns either a dynamic
expression result or an error message. The supported dynamic SQL subset
accepts one source-free scalar SELECT. It rejects relation access, nested
calls and additional statements.

The table counts added and removed lines in each output diff, excluding
headers. A single error can affect many subsequent statements.

| File | Lines at 459 | Lines at 468 | Result or first remaining difference |
| --- | ---: | ---: | --- |
| [interval](DYNAMIC-SCALAR.md) | 127 | 0 | Exact match |
| [strings](REGEXP-COUNT.md) | 1487 | 1189 | Returning capture groups from regexp_matches |
| [timestamptz](ZONED-TRUNC.md) | 1875 | 1764 | Extracting local fields with date_part |
| [multirangetypes](CUSTOM-MULTIRANGES.md) | 309 | 268 | Domain over int4multirange with an upper bound check |

Repeat the checks from milestone 459 and these additional checks in the
project Nix shell.

```sh
for t in interval_clock cross_join dynamic_scalar grouped_joins mixed_joins \
    join_using zoned_trunc regexp_count custom_multiranges; do
    python3 "tests/$t.py" || exit 1
done
make test-routines
```

Strict lint passed on Rust 1.86 and 1.99.1. The integrated checks passed
490 Rust tests (six ignored), 26 Python unit tests, 2,107 SQL comparisons,
205 storage tests and the focused suites above. After the release build,
slice 467 updated a native test for the new CROSS JOIN syntax and checked
the 512-column limit. The release code and upstream fixtures were unchanged.

## Progress on direct failures (459)

The same four files failed directly. Their combined output differences
fell from 4,893 to 3,798 added and removed lines, excluding diff headers.
A single error can affect many later statements.

| File | Lines at 451 | Lines at 459 | First remaining difference |
| --- | ---: | ---: | --- |
| [strings](REGEXP-REPLACEMENTS.md) | 1604 | 1487 | regexp_count |
| [interval](INTERVAL-PARTS.md) | 472 | 127 | Dynamic PL/pgSQL execution with exception handling |
| [timestamptz](ANCIENT-ZONES.md) | 1899 | 1875 | Three-argument date_trunc with an explicit time zone |
| [multirangetypes](INT4MULTIRANGE-STORAGE.md) | 918 | 309 | range_agg over a user-defined text range |

Interval checks cover [ISO input](ISO-INTERVAL-INPUT.md), [numeric
construction](MAKE-INTERVAL.md) and field extraction. The timestamp range
now starts at Julian day zero. Older binaries may reject newly stored
instants below their former lower bound.

For two extra integer multirange containment probes, PostgreSQL 18.7
GiST and bitmap scans omitted a row returned by a sequential scan.
Squeal returned the sequential result for all three plans. The
[focused comparison](INT4MULTIRANGE-STORAGE.md) records this discrepancy.
The upstream schedule ran with its original queries and scan modes.

Repeat the checks from milestones 443 and 451 below and the following
focused suites in the project Nix shell.

```sh
for t in parse_ident portal_startup epoch_interval interval_parts make_interval iso_interval_input \
    ancient_zones regexp_replacements int4multirange_storage; do
    python3 "tests/$t.py" || exit 1
done
```

The corrected release restored all four standalone files affected by
the [initial tokenizer change](MAKE-INTERVAL.md). Both strict lint runs
passed on Rust 1.86 and 1.99.1. The integrated build passed 489 Rust
tests (six ignored), 26 Python unit tests, the focused suites, 2,107 SQL
comparisons, protocol checks and 205 storage tests.

## Progress on direct failures (451)

The four files below still fail. The combined number of added and removed
lines in their output fell from 6,283 to 4,893. These counts exclude diff
headers. One early error can cause many later differences.

| File | Lines at 443 | Lines at 451 | First remaining difference |
| --- | ---: | ---: | --- |
| [strings](SUBSTRING-SIMILAR.md) | 1859 | 1604 | Replacement escapes and capture groups in regexp_replace |
| [interval](STANDARD-INTERVALS.md) | 857 | 472 | ISO 8601 alternative date and time forms |
| [timestamptz](EXTENDED-ZONES.md) | 2030 | 1899 | Lower bound at 4714 BC |
| [multirangetypes](MULTIRANGE-STORAGE.md) | 1537 | 918 | Storing int4multirange for GiST tests |

The [interval qualifier checks](INTERVAL-QUALIFIERS.md) compare field
ranges, fractional precision and column metadata. Both multirange storage
layouts passed restart checks. On one invalid range constructor, Squeal
still sends column metadata before the error. Older binaries may reject
stored timestamps beyond their previous limit.

Run the checks from milestone 443 below plus the following commands
in the project Nix shell.

```sh
for t in standard_intervals interval_qualifiers extended_zones substring_similar multirange_storage; do
    python3 "tests/$t.py" || exit 1
done
```

Strict lint passed on Rust 1.86 and 1.99.1. The integrated build passed
487 Rust tests (six ignored), 26 Python tests, the focused checks above,
2,104 SQL comparisons, protocol checks and 205 storage tests.

## Progress on direct failures (443)

The in-memory release run retained every qualified file from milestone
435. The changes reduced the four output diffs by different amounts.
Each count combines added and removed lines and excludes diff headers.
An early error can affect many later queries, so these numbers do not
measure statements passed.

| File | Lines at 435 | Lines at 443 | First remaining difference |
| --- | ---: | ---: | --- |
| [strings](STRING-ENDS.md) | 2069 | 1859 | SUBSTRING with SIMILAR and ESCAPE |
| [interval](INTERVAL-AGGREGATES.md) | 971 | 857 | Field qualifier after an interval literal |
| [timestamptz](TIMESTAMP-AT-ZONE.md) | 2594 | 2030 | Helsinki conversion in year 205000 |
| [multirangetypes](MULTIRANGE-UNNEST.md) | 3075 | 1537 | Storing nummultirange in a table |

The same diff command shown for milestone 435 below applies here. The
[interval btree checks](INTERVAL-BTREE.md) also cover restart on two
storage layouts. The [legacy string checks](LEGACY-STRINGS.md) cover
statement batches and prepared statements. The zone comparisons document
a remaining difference in when column metadata is sent for some errors.

Run the focused checks in the Nix shell with the pinned reference build.

```sh
make lint
RUST_MIN_STACK=8388608 make test
cargo build --bin squeal
for t in interval_fields interval_operators interval_arithmetic interval_btree \
    interval_aggregates interval_justify timestamp_at_zone relative_dates \
    multirange_unnest text_multirange legacy_strings string_continuation \
    string_ends settings_wire timetz; do
    python3 "tests/$t.py" || exit 1
done
make test-sql
make test-storage
```

Strict lint passed with Rust 1.86 and 1.99.1. The integrated build passed
486 Rust tests (six ignored), 26 Python tests, the focused suites above,
2,102 SQL comparisons and 205 storage tests.

## Progress on direct failures (435)

The table compares output lines added and removed in each unified diff.
Cascading errors can affect many lines. These counts measure the size
of the output differences and carry no credit toward the pass count.

| File | Lines at 427 | Lines at 435 | First remaining difference |
| --- | ---: | ---: | --- |
| [strings](STRING-CONTINUATION.md) | 2113 | 2069 | Disabling standard_conforming_strings |
| [interval](INTERVAL-FIELDS.md) | 1780 | 971 | Ordinary btree index on interval |
| [timestamptz](RELATIVE-DATES.md) | 3432 | 2594 | AT TIME ZONE |
| [multirangetypes](TEXT-MULTIRANGE.md) | 3422 | 3075 | Multirange unnest |

For each run, use its core artifacts directory from the milestone JSON as
`run`. The first two lines of each diff are file headers.

```sh
expected=.cache/core-reference/postgresql-18.7/src/test/regress/expected
for t in strings interval timestamptz multirangetypes; do
    diff -U0 "$expected/$t.out" "$run/regress/results/$t.out" | sed '1,2d' | grep -c '^[+-]'
done
make lint
RUST_MIN_STACK=8388608 make test
cargo build --bin squeal
for t in interval_fields interval_operators interval_arithmetic epoch_interval \
    string_continuation escape_strings relative_dates timestamp_input \
    text_multirange range_subtypes range_outputs range_polymorphism; do
    python3 "tests/$t.py" || exit 1
done
make test-sql
make test-storage
```

Strict lint passed on Rust 1.86 and 1.99.1. The unit suites passed 486 Rust
tests (six ignored) and 26 Python tests. The focused comparisons passed
with the protocol limitation described in [Text multiranges](TEXT-MULTIRANGE.md).
All 2,102 SQL comparisons and 205 storage tests passed. A concurrent debug
rebuild interrupted the first storage run. The suite was rerun after the
debug executable was in place.

## Range verification

The unchanged rangetypes script ran after test_setup on the same server.
It exercises [subtypes](RANGE-SUBTYPES.md), [range domains](RANGE-DOMAINS.md),
[polymorphic routines](RANGE-POLYMORPHISM.md), [named outputs](RANGE-OUTPUTS.md),
[range plans](RANGE-PLANS.md) and [operator classes](RANGE-OPCLASS.md).
The first integration run exposed a regression in enum. Restoring PL/pgSQL
anyenum support and requiring a concrete enum input for overload selection
kept that file passing on the final run.

Run the additional checks in the Nix shell with the pinned reference build.

```sh
make lint && RUST_MIN_STACK=8388608 make test && make test-sql
make test-storage
cargo build --bin squeal
for t in fixed_timezone range_domains domain_range_subtype join_using range_plans \
    range_polymorphism range_outputs range_subtypes composite_ranges \
    range_expression_index range_opclass user_ranges enum_functions; do
    python3 "tests/$t.py" || exit 1
done
```

All focused suites passed. Strict lint passed on Rust 1.86 and 1.99.1.
The integrated build passed 482 Rust tests (six ignored), 26 Python tests,
2,102 SQL comparisons, the protocol checks and 205 storage tests.

At milestone 427 the first differences in the four direct failures involved newline-separated
string literals, relative dates such as `today` for timestamptz, mixed-sign
day and time intervals, and the multirange type for a user-defined text range.

## Timestamp verification (milestone 414)

Both 3030f65a and 8b3ff790 produced the same raw matches and qualified
file lists for each profile. The latter includes the scan dispatch cleanup.
The [timestamp milestone](../evidence/milestones/414-upstream-timestamp.json) records both sets of checksums. The isolated timestamp
script passed on a fresh Squeal database. Run the focused comparisons from
the Nix shell with the pinned reference build installed.

```sh
cargo build --bin squeal --bin squeal-regress
target/debug/squeal-regress run --engine squeal --server target/debug/squeal --in-memory --reference-build .cache/core-reference --profile timestamp
for t in input age bins series format fields; do python3 tests/timestamp_$t.py || exit 1; done
python3 tests/session_sleep.py
RUST_MIN_STACK=8388608 make test && make test-sql
make test-transactions && python3 tests/current_timestamp_storage.py
```

The focused comparisons passed 536 checks, including the elapsed wait
and statement timeout. The wider checks passed 481 Rust tests (six ignored),
26 Python unit tests, 2,102 SQL differential statements and associated
protocol cases, nine transaction tests and two clock storage tests.
At that revision, [compiler checks](TIMESTAMP-SERIES.md#scan-dispatch-recheck)
reported 202 diagnostics on Rust 1.99. [Slice 415](RUST-LINT.md) restored
strict lint on both supported toolchains.

## Earlier verification

After the transaction diagnostics change, c3f5a334 reproduced every
qualified file and every raw match in all four profiles. The
[repeat verification](../evidence/milestones/404-compatibility-recheck.json)
records the commands and artifact hashes. The source pin and runner
manifest were unchanged. The gap at that revision was 96 files, including work on
range types, index creation, query planning and stored routines.

The server sources at feab8a03 are identical to c3f5a334. The intervening
changes record the milestone and correct local historical storage fixtures.
Run these independent checks from the Nix shell.

```sh
RUST_MIN_STACK=8388608 make test && make test-sql
make test-storage
make test-transactions && python3 tests/predicate_locks.py
```

The SQL differential suite reports known differences in planning phases and
parameter behavior separately. For the two compiler environments and lint
results, see [the validation notes](LATERAL-INPUT-INFO.md).

## Reproducing the earlier durable schedule

Use a clean pinned reference build. The runner verifies the exact manifest.
For a cache containing additional extension installs, use a separate clean
build directory. The recorded run used a copy containing just the original
manifest and the files it lists, preserving their contents and permissions.

```sh
nix-shell --run 'make lint test test-upstream-sql test-sql test-column-catalogs'
nix-shell --run 'make CORE_REFERENCE=.cache/core-reference test-standalone-reference test-standalone-release'
nix-shell --run 'make CORE_REFERENCE=.cache/core-reference test-setup'
nix-shell --run 'make CORE_REFERENCE=.cache/core-reference CORE_TIMEOUT=5400 test-core-release'
```

Omit CORE_REFERENCE when .cache/reference is clean. The full run allows
5400 seconds under load. At 47b4733 both standalone
batches passed all 81. The schedule completed with pg_regress exit 1,
132 mismatches and 103 raw matches. The ICU collation test
exited early because ICU collations were absent. Its raw match remains blocked.
The select_distinct_on output matched but create_index failed, so it remains blocked.
The 101 qualified passes include 81 standalone scripts, test_setup and 19 scripts
that rely on its fixtures or earlier schedule stages.
After prerequisite checks, numeric and rangetypes failed directly and 132
scripts were blocked. These status counts include both blocked raw matches.
The [milestone](../evidence/milestones/310-upstream-century.json) records the
revision, selections, checksums and status counts.

## Report fields

Report format 2 separates a test's raw TAP outcome from compatibility eligibility.
The original SQL, expected output, schedule and pinned tool/source verification
remain unchanged. Older format-1 milestone files retain their historical meaning.

Each test records:

| Field | Meaning |
| --- | --- |
| raw_status | passed, failed or not_run according to completed pg_regress TAP lines |
| qualified_pass | Whether this run establishes an unchanged whole-test pass with its recorded prerequisites satisfied |
| unmet_prerequisites | Names from the conservative prerequisite closure that did not themselves qualify in this run |
| score_exclusion_reason | Unobserved result, unverified source, incomplete runner, non-scoring profile, missing prerequisites or output mismatch |
| status | passed for qualified results, failed for observed mismatches without unmet prerequisites, otherwise blocked; unselected tests remain not_run |

Raw output matches never clear blockers on their own. Qualification walks the
upstream schedule order, so a raw match whose setup failed cannot establish a
prerequisite for a later test. An omitted prerequisite also blocks qualification.
The standalone audit in `src/main.rs` covers
`boolean`, `name`, `oid`, `float4`, `bit`, `txid`, `uuid`, `enum`, `money`, `pg_lsn`, `regproc`, `md5`, `lseg`, `line`, `box`, `path`, `polygon`, `circle`, `time`, `timetz`, `inet`, `macaddr`, `macaddr8`, `misc_sanity`, `comments`, `unicode`, `xid`, `mvcc`, `euc_kr`, `copyselect`, `copydml`, `copyencoding`, `create_function_c`, `create_schema`, `index_including`, `index_including_gist`, `create_cast`, `typed_table`, `roleattributes`, `hash_func`, `infinite_recurse`, `sanity_check`, `select_implicit`, `select_having`, `case`, `hash_index`, `delete`, `namespace`, `spgist`, `init_privs`, `security_label`, `lock`, `replica_identity`, `drop_operator`, `password`, `alter_operator`, `async`, `dbsize`, `sysviews`, `tid`, `tidrangescan`, `collate.utf8`, `psql_crosstab`, `psql_pipeline`, `vacuum_parallel`, `maintain_every`, `portals_inflight`, `bitmapops`, `combocid`, `xmlmap`, `functional_deps`, `advisory_lock`, `indirect_toast`, `json_encoding`, `jsonpath_encoding`, `reloptions`, `partition_info`, `predicate`, `numa`, `compression_pglz`, `event_trigger_login`. These files use built-ins, their own objects or the pinned
[regression module](REGRESS-MODULE.md). The encoding test requires the runner's UTF8
database. The standalone batch passes the selected names to pg_regress in
schedule order in one fresh database. Use an individual name as the profile
for a fresh database per file or a negative control.
The portals_p2 script reads onek and onek2. The point script reads POINT_TBL.
Both require test_setup. Hash partitioning uses its operator classes, prepare uses
tenk1 and road, numerology reads its numeric tables, and tidscan and write_parallel
use tenk1. The create_operator, create_role and dependency scripts need setup
grants. The database script needs the setup tablespace, float8 reads float8_tbl,
and select_into reads onek, onek2 and int8_tbl. Other unaudited scripts retain
the conservative closure of all earlier schedule stages. An output match alone does not
establish a smaller set of prerequisites.

`raw_output_matches` counts output matches regardless of eligibility.
`squeal_upstream_passes` counts qualified Squeal tests individually. Thus an
independent boolean match still counts when unrelated tests mismatch. Reference
PostgreSQL passes never increment the Squeal counter. Negative controls and the
transactions-probe profile never qualify, even if their raw output matches.

`success` still describes the complete command outcome. A normal pg_regress exit
1 with every selected TAP result and a live server sets `regression_completed`
true, retains a nonzero command exit, and may contain qualified independent
passes. A timeout, interruption, crash, missing selected TAP result, duplicate or
unselected TAP record, fatal pg_regress exit, source verification failure or
cleanup failure cannot establish compatibility credit. Raw records that were
observed are retained, while the report error and invocation logs explain the
runner failure. This intentionally treats incomplete runs conservatively.

An output mismatch is not automatically classified as unsupported SQL. When its
prerequisites failed, the result is blocked with the raw mismatch retained. When
they succeeded, the result is failed with cause unspecified. Read the retained
diffs to distinguish unsupported constructs, engine bugs and other differences;
the runner does not guess those causes from SQL error strings.

## Full-core diagnostic

```sh
nix-shell --run 'cargo build && cargo run -- run --engine squeal --server target/debug/squeal --profile core-diagnostic --timeout-secs 120'
```

This profile selects the complete original schedule and reports origin
unchanged_upstream_diagnostic. Existing `--engine squeal --profile core` also
uses that origin, so the older spelling cannot bypass qualification. Reference
`--profile core` remains the reference baseline. A diagnostic is expected to
return nonzero while most SQL is unsupported; inspect report.json rather than
treating that exit as proof that no independent tests passed.

The timeout bounds each subprocess, including pg_regress, not archive verification
or the total command. For a bounded host run, an outer wall-time limit and ordinary
shell file-size/address-space limits may be applied as additional safeguards.
They must be recorded with the run; a limit-induced failure is an incomplete
diagnostic, not an SQL compatibility result. Do not remove timeouts merely to
force the schedule to finish.

## Client file and process boundaries

pg_regress now starts in its owned `evidence/runs/.../regress` directory, recorded
as regression_working_directory. Relative client output no longer starts in the
repository checkout. The existing isolated HOME, cleared ambient libpq variables,
loopback server ownership, process groups and timeout cleanup remain in force.
This is process ownership and working-directory isolation, not a filesystem or
network sandbox.

The pinned src/test/regress/pg_regress.c initialize_environment sets
PG_ABS_BUILDDIR to outputdir and PG_ABS_SRCDIR to inputdir. Inspected psql.sql file
output at lines 1507 onward derives paths from PG_ABS_BUILDDIR/results. Its literal
shell command at line 1107 is inside a false conditional. Backticks at lines
1034, 1041 and 1042 test ignored extra arguments or false conditionals; upstream
psql, not Squeal, interprets those client commands. A source-wide search found
no additional backtick shell commands except literal XML text. No fixtures were
modified to suppress client behavior. Arbitrary future fixture changes need a
fresh review; this inspection does not grant a general client-command sandbox.

## Validation

Pure reporting tests cover failed and omitted prerequisites, transitive blockers,
independent passes in an unsuccessful run, unverified/incomplete runs, non-scoring
profiles, absent TAP records, and duplicate/unselected records. These exercise
the actual classification code without modifying upstream fixtures.

The real reference runner suite checks success, negative controls, invalid source
and version pins, missing/exiting servers, startup and regression timeouts,
refused connections, server crash and SIGTERM cleanup. Standalone Squeal boolean
checks verify that valid existing compatibility evidence still scores.

Validation on 2026-11-28:

```sh
nix-shell --run 'cargo fmt && make test && make lint && cargo build && python3 tests/reference_runner.py && cargo run -- run --engine squeal --server target/debug/squeal --profile boolean'
nix-shell --run 'python3 tests/reference_runner.py ReferenceRunnerTest.test_squeal_boolean_and_negative_control'
```

Both commands exited 0. Fourteen Rust tests, six bootstrap tests, formatting and
Clippy passed. The twelve existing real reference scenarios passed; the new
Squeal positive/negative scenario passed separately after it was added, giving
thirteen scenarios in the resulting suite. The standalone Squeal boolean run at
evidence/runs/1795905782501018858-2544327-squeal/report.json records one raw match,
one qualified pass and source verification. Raw artifacts remain local to this
worktree and are not committed. No full-core Squeal diagnostic was run as part
of this isolated implementation; the integrated diagnostic uses the final engine.

The subsequent integrated full-core diagnostic completed all 235 tests at clean
revision 626e7a992d480a3411d6ae22b14ac44680d94192. It retained two raw matches
(boolean and comments), one qualified pass (boolean), and a normal mismatch exit.
See STATUS.md and evidence/milestones/009-core-diagnostic.json for the exact
invocation, hashes, resource limits and prerequisite-qualified interpretation.

## Shared fixtures

Use the optimized build for schedules that import shared tables. The focused
target executes just the unchanged initial test_setup stage.

```sh
nix-shell --run 'make CORE_REFERENCE=.cache/core-reference test-setup'
nix-shell --run 'make CORE_REFERENCE=.cache/core-reference CORE_TIMEOUT=5400 test-core-release'
```

At 5d85240 both commands completed with pg_regress exit 1. All setup table
definitions, imports and maintenance commands completed. The fixture file
still had 15 errors across schema grants, tablespaces, range types, functions
and operator classes. The [full schedule](../evidence/milestones/047-shared-fixtures.json)
retained 14 qualified passes among 17 raw matches.

At 6cc06ee the [focused setup check](../evidence/milestones/056-setup-hash.json)
differed only on four C function declarations. The remaining functions are
binary_coercible, expanded_record_identity, expanded_record_info and
expanded_record_field_text. They depend on the PostgreSQL regression module.
The isolated server does not load arbitrary PostgreSQL shared libraries.
The setup file still fails and no dependent pass is awarded.

## In-memory compatibility runs

The optional `--in-memory` flag omits the Squeal data directory and records
the volatile storage mode in report.json. The default still uses synced
storage. The memory run retains the source and tool verification, original
schedule, TAP parsing and prerequisite requirements. Use it for SQL
compatibility only. It supplies no restart or durability evidence.

```sh
cargo test --bin squeal-regress
cargo build --bin squeal-regress --bin squeal
target/debug/squeal-regress run --engine squeal --server target/debug/squeal --reference-build .cache/core-reference --in-memory --profile boolean
target/debug/squeal-regress run --engine squeal --server target/debug/squeal --reference-build .cache/core-reference --in-memory --profile boolean --negative-control
target/debug/squeal-regress run --engine reference --in-memory
```

Nine runner unit tests passed. The boolean smoke test qualified one file.
The negative control returned failure with zero matches and zero passes.
The reference invocation rejected the flag. Both Squeal reports recorded
in-memory storage. These development probes are separate from milestones.
