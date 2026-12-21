# Default storage settings

Squeal accepts `default_tablespace = ''` and `default_tablespace = 'pg_default'`.
Both select its existing database-local storage location. The configured spelling
is retained for SHOW and set_config, with ordinary SET, SET LOCAL, RESET and
transaction rollback behavior. Settings belong to sessions and reset on reconnect.

`default_table_access_method` supports only `heap`, the compatibility name for
Squeal's existing native row storage. This does not claim PostgreSQL heap-file
compatibility. There is no alternate placement or table-storage implementation
that these settings could silently select: unsupported choices fail explicitly.
The settings do not change the catalog or WAL format.

An empty access-method value fails with PostgreSQL's 22023 diagnostic and detail.
Other alternatives fail with 0A000, including pg_global, custom tablespaces,
index access methods and differently cased or space-padded quoted strings.
Those rejection codes deliberately differ from some PostgreSQL results. Ordinary
unquoted SQL identifiers still undergo the existing parser's case folding.

Neither setting is reported through ParameterStatus. Explicit TABLESPACE/USING
clauses, custom tablespace/access-method catalogs, shared relations and additional
storage backends remain unsupported. A future implementation of another storage
choice must replace the currently enforced single-backend invariant with real
placement/access selection.

## Qualification

```sh
nix-shell --run 'make lint test test-default-storage-settings test-settings-wire'
```

The live probe records 54 exact PostgreSQL/Squeal conversations, plus ten native
unsupported-alternative rejections with PostgreSQL observations kept separately.
It exercises transactional state, failed assignments, prepared set_config, real
table creation and writes under both accepted placement spellings, and recovery
of both tables after a killed/restarted Squeal process. Quoted value handling
follows the pinned source in tablespace.c, tableamapi.c and guc_tables.c.

The unchanged dump now passes both settings and creates 49 tables, 40 sequences,
40 sequence ownership attachments and all eight functions. It stops at line 1968
on COMMENT ON TABLE public.posts. Full schema/data restore, trigger attachment
and actual Discourse boot/request replay remain unfinished. No additional whole
upstream regression-file pass is claimed.
