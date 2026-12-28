# Investigating the upstream score

Run this against a retained Squeal artifact directory.

~~~sh
python3 scripts/regression-gaps.py evidence/runs/1798410139533313776-3590160-squeal
~~~

The script reads report.json and regress/regression.diffs without changing
either. It verifies that the diff contains every failed file exactly once.
The files section lists the first added ERROR line and the number of
added ERROR lines for each failure. The summary groups quoted identifiers
and unsupported function signatures. The original first message remains
available for investigation.

First error counts attribute a file to one category. Affected files counts
each category once per file, so those totals overlap. A file can fail
entirely on results, formatting or missing errors. Even the first added
error may follow an earlier output difference. These diagnostics suggest
where to investigate. They cannot predict how many files a fix will pass.

The [671ee7f run](../evidence/milestones/067-upstream-having.json) had
213 mismatches. The first added error reported an unknown type in 28
files, unsupported trailing clauses in 25, expected table in 25 and an
unknown setting in 13. In 72 files at least one later error reported
an already aborted transaction. Three raw matches were unqualified.

The [62aca5b run](../evidence/milestones/084-upstream-pipeline.json) had
208 mismatches. The first added error reported an unknown type in 25
files, expected table in 25, unsupported trailing clauses or multiple
statements in 24 and an unknown setting in 13. Aborted transactions
appeared in 72 files. The four unqualified matches were char, varchar,
int2 and collate.icu.utf8.

The [2858451 run](../evidence/milestones/089-upstream-sanity.json) had
203 mismatches. The first added error was “expected table” in 25 files,
an unknown type in 23, unsupported trailing clauses or multiple statements
in 21, an unsupported function signature in 14 and an unknown setting in
13. In 72 files a transaction error also suppressed later commands.
The int4 output now matches alongside the four earlier unqualified files.

The [24e1894 run](../evidence/milestones/099-upstream-time.json) qualified
28 of 235 files. Of the other 207 files, 202 differed and five matched
without qualifying. The first added error was “expected table” in 25 files,
an unknown type in 22, unsupported trailing clauses or multiple statements
in 21, an unsupported function signature in 14 and an unknown setting in
13. Aborted transactions appeared in 72 files.

The pg_lsn transcript illustrates the difference between statement
coverage and a whole-file pass. All 100 DISTINCT rows matched, but the
one EXPLAIN query produced an error instead of a query plan. That single
difference disqualifies the file. The same scoring rule applies to error
positions, field labels and row order.

The [27e5c04 run](../evidence/milestones/105-upstream-series.json) qualified
30 of 235 files. All 28 previous passes held. The shared series planner
resolved the pg_lsn plan difference and timetz matched through the final
view and session-zone queries. Of the remaining 205 files, 200 differed
and five matched without qualifying.

The first 69 lines of create_table_like matched, up from 11. The first
difference was an error on GENERATED ALWAYS AS IDENTITY. The following
psql table description also needs schema-qualified operators in catalog
queries. The DDL probe separately checks 62 observations across both
storage layouts, including restart.

## Table plans, generated values and enums

The [4e0ff8b run](../evidence/milestones/111-upstream-table-plans.json)
retained the same 30 qualified files and 35 raw matches as 27e5c04.
Across the 200 differing files, the total number of added ERROR lines in
regression.diffs fell from 41,102 to 40,209. Counts fell in 58 files and
rose in none. One unsupported statement can cause many subsequent errors,
so this count cannot measure statement compatibility.

| File | Added errors at 27e5c04 | Added errors at 4e0ff8b |
| --- | ---: | ---: |
| generated_stored | 440 | 297 |
| generated_virtual | 460 | 353 |
| identity | 258 | 179 |
| create_table_like | 162 | 117 |
| enum | 123 | 94 |
| btree_index | 81 | 77 |

The first 70 lines of enum matched, up from 8. ALTER TYPE ADD VALUE is
the next difference. In create_table_like, psql can now find the relation
and read table details. Its column query still needs outer references in
scalar subqueries and the three-argument pg_get_expr. The btree_index
script still diverges at explicit operator classes after 42 matching lines.

## Enum order, B-tree classes and correlated catalog queries

The [f98a5bc run](../evidence/milestones/117-upstream-enum-order.json)
kept all 30 qualified passes and 35 raw matches. Relative to 4e0ff8b,
29 scripts had fewer added ERROR lines and one had more. The total fell
from 40,209 to 40,015. The extra error in with came from an INSERT after
temporary inheritance failed. The final grouped DROP in triggers now
removes the leftover public child2 table that previously took that row.

| Script | Matching prefix before | Matching prefix after | First remaining difference |
| --- | ---: | ---: | --- |
| enum | 70 | 335 | SET enable_seqscan |
| btree_index | 42 | 155 | Row comparison on proname and pronamespace |
| create_table_like | 70 | 70 | Missing pg_constraint in psql table description |

Prefix lengths count consecutive identical lines starting at the beginning
of each shared-schedule result. The psql column discovery query now
succeeds, but the subsequent constraint lookup still prevents psql from
printing the table. Individual query checks cover both pg_get_expr
signatures and identity and generation flags.

## Scan settings, row comparisons and constraints

The [479484d run](../evidence/milestones/123-upstream-scan-settings.json)
retained all 30 qualified passes and 35 raw matches. Compared with
f98a5bc, added ERROR lines fell from 40,015 to 39,585. Counts dropped
in 57 files and increased in none.

| Script | Matching prefix before | Matching prefix after | First remaining difference |
| --- | ---: | ---: | --- |
| enum | 335 | 429 | CREATE DOMAIN over an enum |
| btree_index | 155 | 155 | EXPLAIN for the pg_proc composite index |
| create_table_like | 70 | 70 | Nested ARRAY subquery in the psql policy query |

The B-tree row predicates execute and the ordered abs lookups match.
The file still has 50 added ERROR lines, down from 72. The psql
foreign-key lookup now succeeds before the policy query.

An intermediate run at 903d7f3 hit the cross join limit on two
type_sanity queries after pg_proc grew. [Bounded equality probes](COMMA-EQUIJOIN.md)
restored the previous type_sanity output without raising the limit.
