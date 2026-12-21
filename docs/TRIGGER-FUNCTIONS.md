# Durable native trigger functions

Squeal supports zero-argument, trigger-returning PL/pgSQL function definitions.
CREATE FUNCTION installs actual schema-qualified metadata and body text;
CREATE OR REPLACE FUNCTION changes the definition without changing its OID.
DROP FUNCTION removes the definition. All three operations are transactional.
Identity reservations survive rollback and crashes, so recreating a rolled-back
function receives a different identity.

```sql
CREATE SCHEMA routines;
CREATE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.source = 1 THEN
    RETURN NULL;
  END IF;
  RETURN NEW;
END;
$$;
SELECT 'routines.guard'::regproc::text;
```

The registry invokes the [native body interpreter](NATIVE-TRIGGER-BODY.md) by
identity. Trigger attachment and the row-writer callback remain unfinished, so
SQL cannot yet invoke this function as a trigger. Direct scalar calls fail with
0A000, as they do in PostgreSQL. A nonexistent function instead fails resolution.
Qualified call syntax retains separate schema and name identifiers, including
quoted identifiers containing dots.

## Validation and recovery

With check_function_bodies on, creation/replacement compiles the body and rejects
unsupported or malformed bodies before publication. With it off, bounded body
text is stored without compilation. Recovery preserves such deliberately deferred
bodies; invocation compiles them and returns their actual error. Turning the
setting back on does not retroactively validate already stored bodies.

The versioned routine registry records namespace identity, function identity,
name and raw body. Its format defines the fixed language, zero-argument signature,
trigger return type and default attributes. Namespaces, uniqueness, allocator
bounds, cross-object identity collisions, body bounds and total memory charges
are checked during recovery. Catalogs without the field load with no routines.
Older binaries cannot read this new field. The newly reserved pg_proc catalog
name also rejects an old store containing a conflicting public relation.

The native registry is limited to 128 functions. Body size is limited to 64 KiB,
including when validation is disabled. Existing catalog and snapshot budgets
include the stored definitions and their generated catalog rows.

## Catalog and SQL limits

pg_proc currently exposes only these stored native routines, with oid, proname,
pronamespace, prorettype, pronargs, prosrc, provolatile, proisstrict, prosecdef,
proparallel, prokind and proretset. It is not a complete catalog of built-ins or
extension functions. regproc input/output resolves actual stored identities.
This does not add the trigger pseudo-type to general SQL value support.

Only the default attributes are accepted. Arguments, other return types or
languages, SQL bodies, ALTER FUNCTION, comments, DROP CASCADE/IF EXISTS and
non-default security/volatility attributes remain unsupported. Public function
names colliding with built-in/extension signatures or special SQL syntax are explicitly rejected.
Custom schema creation works; general custom search_path lists remain outside
the existing session setting subset. Functions in pg_catalog are unsupported.

## Qualification

```sh
nix-shell --run 'make lint test test-routines test-storage test-sql'
```

Live qualification records 42 exact conversations, 16 SQLSTATE comparisons and
six per-server identity checks. These cover catalog fields, body text, identity invariants,
creation/replacement/drop rollback, regproc, quoted names, validation settings
and prepared utility execution. Parse and Describe do not install functions;
Execute observes the current setting. Crash tests cover both WAL layouts with
checkpoint-every-write and WAL-only recovery, committed/deferred bodies, an
uncommitted function and allocator reservation, replacement and deletion.
Checksum-valid catalog corruption is rejected separately.

This milestone moved the unchanged Discourse dump through all eight functions
to default_tablespace at line 216. Subsequent [storage-setting support](DEFAULT-STORAGE-SETTINGS.md)
moves it further into table creation. Trigger attachment, complete
schema restore and actual Discourse boot remain unqualified. This milestone does
not add a whole upstream regression-file pass.
