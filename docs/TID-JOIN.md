# CTID equality joins

For an equality between CTIDs on two permanent heaps, the planner can
build a hash table keyed by the right heap's live addresses. Turning
enable_hashjoin off selects a nested loop with a sorted address lookup
for a filtered outer input or a left join. Other supported inner joins
sort both address streams and merge them. A left join emits nulls for
an absent address. Column wildcards skip the hidden CTID slots.

These methods accept direct column projections or a single count(*),
with an optional one-sided column comparison against a literal. The
choice is a heuristic for this family of joins. PostgreSQL's general
cost model, spilling and parallel execution are outside this scope.

The unchanged tidscan script after test_setup matches for both small
nested loops and the two bulk join plans. tests/tid_join.py compares
unequal table sizes and missing matches against PostgreSQL as well.
