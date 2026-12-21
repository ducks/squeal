# Table and column comments

`COMMENT ON TABLE` and `COMMENT ON COLUMN` store actual descriptions in the
native catalog. `pg_description` exposes their relation OID, class OID 1259,
attribute number (zero for the table), and text alongside extension comments.
Column numbers follow their declared order, starting at one.

Replacement, NULL removal and empty-string removal are transactional. Clearing
a comment still resolves its target and rejects missing tables or columns.
Qualified and quoted identifiers use ordinary resolution. Dropping a table
removes its descriptions; creating another table with that name allocates a new
identity and does not inherit them. Parse/Describe of a prepared COMMENT does
not apply the change; Execute does.

Descriptions survive committed WAL/checkpoint recovery. Older catalogs without
the field load with no relation descriptions. Recovery rejects orphan OIDs,
invalid attribute numbers, empty entries, NULs and oversized payloads. Bounds
are 4,096 descriptions, 64 KiB per description and the existing total catalog
budget. Read snapshots retain their own comment metadata and charge it against
the portal budget.

This does not implement comments on sequences, functions, views or arbitrary
PostgreSQL object kinds. Native user tables currently live in public. General
pg_class introspection and obj_description/col_description helpers remain gaps.

## Qualification

```sh
nix-shell --run 'cargo fmt && make lint test test-relation-comments test-storage'
```

The focused live test compares 33 successful conversations exactly with pinned
PostgreSQL 18.7, plus three SQLSTATE comparisons. Storage tests kill and restart
the process under both WAL layouts and checkpoint intervals, and reject
checksum-valid corruption in WAL and checkpoint records. Unit tests cover
identity lifecycle, bounds, legacy decoding and snapshot isolation/accounting.

The unchanged Discourse dump passes table/column comments and next stops on
`CREATE VIEW public.badge_posts` at line 2131. Full restore and actual Discourse
boot/request replay remain unqualified. No new upstream whole-file pass is
claimed.
