# Extension comments

COMMENT ON EXTENSION stores a comment on an installed native extension. Hstore
is currently the supported installation. Replacements are transactional; NULL
and the empty string remove the comment, matching PostgreSQL. Comments do not
depend on search_path. Missing extensions fail with 42704.

pg_description exposes actual stored comments through objoid, classoid,
objsubid and description. Extension rows use the installation's allocated OID,
pg_extension's class OID (3079), and subobject zero. Deleted comments have no
row. This does not provide comments for all PostgreSQL built-ins or implement
COMMENT on other object kinds. General ownership and privilege checks remain
outside the current development-trust model.

Comments are limited to 64 KiB of UTF-8 bytes. Oversized comments fail with
54000 before publication. Catalog accounting includes the comment and generated
description cache. Stored empty, NUL-containing and oversized strings are
rejected during recovery, including records with otherwise valid checksums.

Older hstore installations without a comment field load the extension's default
control-file description. Explicit deletion is serialized as null, so it stays
deleted after restart. CREATE EXTENSION IF NOT EXISTS preserves an edited or
deleted comment. Installation identity remapping preserves the comment.

## Verification

```sh
nix-shell --run 'cargo build --bin squeal && python3 tests/extension_comments.py'
nix-shell --run 'make lint test test-storage'
```

The focused probe compares real PostgreSQL and Squeal sessions, including
replacement, removal, rollback, missing extensions and empty search_path.
Separate Squeal checks cover the explicit size limit and process-kill recovery
with frequent checkpoints and WAL-only recovery. The storage suite exercises
valid-checksum corruption and legacy records in both layouts. These probes do
not award complete upstream regression-file passes.
